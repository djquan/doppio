import { openDB, type DBSchema, type IDBPDatabase } from 'idb';
import type { Document, FilePage, Highlight, Subscription } from '../api/types.ts';
import type { Op } from '../sync/ops.ts';
import { countDocument, emptyCounts, type Counts } from './counts.ts';

export interface OutboxEntry {
  seq?: number;
  op: Op;
  /** Bumped when a later edit is folded into this entry, so an in-flight send does not delete it. */
  rev: number;
  /**
   * Set when this makes a highlight that the server had before, in case it answers that the highlight
   * was deleted. `stays` accepts that. `returns` makes it under a new id, because a note was typed since.
   */
  ifDeleted?: 'stays' | 'returns';
}

export interface ContentRow {
  document_id: string;
  content_id: number;
  html: string;
  /** Image URLs inside the body, so eviction can drop them from the cache too. */
  images: string[];
  /** The pages of a PDF, once a person looked at them. */
  pages?: FilePage[];
  opened_at: number;
}

interface Schema extends DBSchema {
  documents: {
    key: string;
    value: Document;
    indexes: { 'by-location': [string, number] };
  };
  highlights: {
    key: string;
    value: Highlight;
    indexes: { 'by-document': string; 'by-time': number };
  };
  counts: { key: 'unseen'; value: Counts };
  subscriptions: { key: string; value: Subscription };
  content: { key: string; value: ContentRow };
  outbox: { key: number; value: OutboxEntry };
  meta: { key: string; value: unknown };
}

export type Db = IDBPDatabase<Schema>;

export const dbNameFor = (userId: string) => `doppio-${userId}`;

/**
 * Why the local copy cannot be used. `blocked` and `slow` may pass by themselves. `replaced` and
 * `closed` end a copy that was open.
 */
export type Trouble = 'blocked' | 'slow' | 'newer' | 'failed' | 'replaced' | 'closed';

const SLOW_MS = 8000;

/**
 * Raise this when a store changes, and also when the app starts to use a field or a kind of change
 * that the last version ignored, or queues a new kind of request. Upgrading reads the whole library
 * again. An app that is older than the copy then leaves it alone.
 */
export const VERSION = 5;

/** Every version has to let go when a later one wants to upgrade, or that one never opens. */
export async function openReplica(userId: string, onTrouble: (t: Trouble) => void = () => {}, version = VERSION): Promise<Db> {
  const warn = () => onTrouble('slow');
  let slow = setTimeout(warn, SLOW_MS);
  function progress() {
    clearTimeout(slow);
    slow = setTimeout(warn, SLOW_MS);
  }
  try {
    return await open(userId, onTrouble, version, progress);
  } catch (e) {
    onTrouble((e as DOMException).name === 'VersionError' ? 'newer' : 'failed');
    throw e;
  } finally {
    clearTimeout(slow);
  }
}

function open(userId: string, onTrouble: (t: Trouble) => void, version: number, progress: () => void): Promise<Db> {
  return openDB<Schema>(dbNameFor(userId), version, {
    blocked: () => onTrouble('blocked'),
    blocking(_current, next, event) {
      (event.target as unknown as IDBDatabase).close();
      if (next !== null) onTrouble('replaced');
    },
    terminated: () => onTrouble('closed'),
    async upgrade(db, _from, _to, tx) {
      // An older check for unsent changes could leave a version 1 database with no stores.
      if (db.objectStoreNames.length) {
        const docs = tx.objectStore('documents') as unknown as IDBObjectStore;
        if (docs.indexNames.contains('by-subscription')) docs.deleteIndex('by-subscription');
        await tx.objectStore('meta').put(0, 'cursor');
      } else {
        const docs = db.createObjectStore('documents', { keyPath: 'id' });
        docs.createIndex('by-location', ['location', 'sort_at']);
        const hls = db.createObjectStore('highlights', { keyPath: 'id' });
        hls.createIndex('by-document', 'document_id');
        hls.createIndex('by-time', 'highlighted_at');
        db.createObjectStore('subscriptions', { keyPath: 'id' });
        db.createObjectStore('content', { keyPath: 'document_id' });
        db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
        db.createObjectStore('meta');
      }
      if (!db.objectStoreNames.contains('counts')) {
        const store = db.createObjectStore('counts');
        const docs = tx.objectStore('documents');
        const counts = emptyCounts();
        let after: IDBKeyRange | undefined;
        for (;;) {
          const batch = await docs.getAll(after, 512);
          for (const doc of batch) countDocument(counts, doc, 1);
          if (batch.length < 512) break;
          // A large upgrade is still moving. Asking the reader to restart would interrupt it.
          progress();
          after = IDBKeyRange.lowerBound(batch[batch.length - 1]!.id, true);
        }
        await store.put(counts, 'unseen');
      }
    },
  });
}

/** Inspect a library of any version without creating one if it disappeared meanwhile. */
async function openExisting(name: string): Promise<Db | null> {
  let missing = false;
  try {
    return await openDB<Schema>(name, undefined, {
      upgrade(_db, _old, _new, tx) {
        missing = true;
        tx.done.catch(() => {});
        tx.abort();
      },
      blocking: (_current, _next, event) => (event.target as unknown as IDBDatabase).close(),
    });
  } catch (error) {
    if (missing) return null;
    throw error;
  }
}

/** The images shown by any library in this browser. Several people can share one. */
export async function imagesInUse(): Promise<Set<string>> {
  const used = new Set<string>();
  for (const { name } of await indexedDB.databases()) {
    if (!name?.startsWith(dbNameFor(''))) continue;
    const db = await openExisting(name);
    if (!db) continue;
    try {
      if (!db.objectStoreNames.length) continue;
      for (const row of await db.getAll('content')) for (const url of [...row.images, ...(row.pages ?? []).map((p) => p.image_url)]) used.add(url);
      for (const doc of await db.getAll('documents')) if (doc.image_url) used.add(doc.image_url);
    } finally {
      db.close();
    }
  }
  return used;
}

/** How many requests wait in a copy of any version. */
export async function unsentIn(userId: string): Promise<number> {
  const db = await openExisting(dbNameFor(userId));
  if (!db) return 0;
  try {
    return db.objectStoreNames.contains('outbox') ? await db.count('outbox') : 0;
  } finally {
    db.close();
  }
}

export async function deleteReplica(userId: string): Promise<void> {
  await new Promise<void>((resolve) => {
    const req = indexedDB.deleteDatabase(dbNameFor(userId));
    req.onsuccess = req.onerror = req.onblocked = () => resolve();
  });
}

export async function getMeta<T>(db: Db, key: string): Promise<T | undefined> {
  return (await db.get('meta', key)) as T | undefined;
}

/** Rows whose request was dropped or may have lost, to be read again. */
export const REFETCH = 'refetch';

export const replacedBy = (id: string) => `replaced:${id}`;

/** The id a row has by now, after any number of replacements. `readMeta` reads one key. */
export async function currentId(readMeta: (key: string) => Promise<unknown>, id: string): Promise<string> {
  const next = await readMeta(replacedBy(id));
  return typeof next === 'string' ? currentId(readMeta, next) : id;
}

/** A save or follow that finds the row already there gets another id. This is that id, or the same one. */
export const replacementOf = (db: Db, id: string): Promise<string> => currentId((key) => db.get('meta', key), id);
