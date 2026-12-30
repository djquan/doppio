import { openDB, type DBSchema, type IDBPDatabase, type IDBPTransaction, type StoreNames } from 'idb';
import type { Document, FilePage, Highlight, Subscription } from '../api/types.ts';
import type { RecoveredHighlight } from '../lib/highlight.ts';
import type { Op } from '../sync/ops.ts';
import { countDocument, emptyCounts, type Counts } from './counts.ts';
import { lookupFor, type Lookup } from './lookup.ts';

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
  /** The pages of a PDF, once a person looked at them. */
  pages?: FilePage[];
}

/** Enough to manage offline copies without loading their text or PDF pages. */
export interface ContentInfo {
  document_id: string;
  content_id: number;
  opened_at: number;
  images: string[];
  page_images: string[];
}

function legacyInfo(row: ContentRow & Partial<ContentInfo>): ContentInfo {
  return {
    document_id: row.document_id,
    content_id: row.content_id,
    opened_at: row.opened_at ?? 0,
    images: row.images ?? [],
    page_images: row.pages?.map((p) => p.image_url) ?? [],
  };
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
  pins: { key: string; value: true | string | { pages: true } }; // Text, the batch that added it, or a whole PDF.
  lookup: {
    key: string;
    value: Lookup;
    indexes: { 'by-page': string; 'by-download': [number, number]; 'by-reading': number };
  };
  subscriptions: { key: string; value: Subscription };
  contentInfo: { key: string; value: ContentInfo; indexes: { 'by-opened': number } };
  content: { key: string; value: ContentRow };
  outbox: { key: number; value: OutboxEntry };
  recovered: { key: number; value: RecoveredHighlight };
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
export const VERSION = 16;

async function eachDocument(
  read: (after: IDBKeyRange | undefined, limit: number) => Promise<Document[]>,
  visit: (doc: Document) => void | Promise<unknown>,
  progress?: () => void,
) {
  let after: IDBKeyRange | undefined;
  for (;;) {
    const batch = await read(after, 512);
    await Promise.all(batch.map(visit));
    if (batch.length < 512) return;
    progress?.();
    after = IDBKeyRange.lowerBound(batch[batch.length - 1]!.id, true);
  }
}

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
    async upgrade(db, from, _to, tx) {
      // idb does not await this callback. A thrown conversion error must also abort the upgrade.
      tx.done.catch(() => {});
      try {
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
          db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
          db.createObjectStore('meta');
        }
        const countsStore = db.objectStoreNames.contains('counts') ? undefined : db.createObjectStore('counts');
        const lookup = db.objectStoreNames.contains('lookup') ? undefined : db.createObjectStore('lookup');
        if (lookup) {
          lookup.createIndex('by-page', 'page');
          lookup.createIndex('by-download', 'download');
        }
        const entries = lookup ?? tx.objectStore('lookup');
        const addReading = !entries.indexNames.contains('by-reading');
        if (addReading) entries.createIndex('by-reading', 'reading');
        // Version 16 includes early passages and the outer pages of books and PDFs.
        const rebuildReading = addReading || from < 16;
        if (countsStore || lookup || rebuildReading) {
          const docs = tx.objectStore('documents');
          const counts = emptyCounts();
          await eachDocument((after, limit) => docs.getAll(after, limit), (doc) => {
            if (countsStore) countDocument(counts, doc, 1);
            if (lookup || (rebuildReading && doc.progress_at)) return entries.put(lookupFor(doc), doc.id);
          }, progress);
          await countsStore?.put(counts, 'unseen');
        }
        if (!db.objectStoreNames.contains('pins')) db.createObjectStore('pins');
        if (!db.objectStoreNames.contains('recovered')) db.createObjectStore('recovered', { autoIncrement: true });
        if (!db.objectStoreNames.contains('content')) db.createObjectStore('content', { keyPath: 'document_id' });
        if (!db.objectStoreNames.contains('contentInfo')) {
          const info = db.createObjectStore('contentInfo', { keyPath: 'document_id' });
          // Read old books one at a time. Leave the originals in place, even with little disk space.
          for (let at = await tx.objectStore('content').openCursor(); at; at = await at.continue()) {
            await info.put(legacyInfo(at.value));
            progress();
          }
        }
        const info = tx.objectStore('contentInfo');
        if (!info.indexNames.contains('by-opened')) info.createIndex('by-opened', 'opened_at');
      } catch {
        try {
          tx.abort();
        } catch {
          // A failed IndexedDB request may already have aborted it.
        }
      }
    },
  });
}

/** Inspect a library of any version without creating one if it disappeared meanwhile. */
export async function openExisting(name: string): Promise<Db | null> {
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
      const collect = (info: ContentInfo) => {
        for (const url of info.images) used.add(url);
        for (const url of info.page_images) used.add(url);
      };
      if (db.objectStoreNames.contains('contentInfo')) {
        for (const info of await db.getAll('contentInfo')) collect(info);
      } else if (db.objectStoreNames.contains('content')) {
        // Someone else's copy may still be on an older version. Only they can upgrade it.
        for (let at = await db.transaction('content').store.openCursor(); at; at = await at.continue()) collect(legacyInfo(at.value));
      }
      if (db.objectStoreNames.contains('documents')) {
        const docs = db.transaction('documents').store;
        await eachDocument((after, limit) => docs.getAll(after, limit), (doc) => {
          if (doc.image_url) used.add(doc.image_url);
        });
      }
    } finally {
      db.close();
    }
  }
  return used;
}

type WorkTransaction = IDBPTransaction<Schema, StoreNames<Schema>[], 'readonly' | 'versionchange'>;

async function readWork(version: number, tx: WorkTransaction) {
  const copies = tx.objectStoreNames.contains('recovered');
  if (!copies && version >= 12) throw new Error('Cannot inspect recovered highlights');
  const [entries, keys] = await Promise.all([
    tx.objectStore('outbox').getAll(),
    copies ? tx.objectStore('recovered').getAllKeys() : [],
  ]);
  return { version, revisions: entries.map(({ seq, rev }) => [seq, rev] as const), keys };
}

export type LocalWork = Awaited<ReturnType<typeof readWork>>;

/** Read queued revisions and recovered keys from one snapshot without retaining the article text. */
export async function localWork(db: Db): Promise<LocalWork> {
  const copies = db.objectStoreNames.contains('recovered');
  const tx = db.transaction(copies ? ['outbox', 'recovered'] : ['outbox']);
  const [work] = await Promise.all([readWork(db.version, tx), tx.done]);
  return work;
}

export function resetWarning(userId: string, { version, revisions, keys }: LocalWork) {
  return { userId, count: revisions.length + keys.length, stamp: JSON.stringify([version, revisions, keys]) };
}

// Only an empty shell can reach this version. A crash before deletion must not let an
// ordinary open repopulate the library while another tab finishes removing it.
const DISCARDED = 2_147_483_647;

export async function unsentIn(userId: string) {
  const db = await openExisting(dbNameFor(userId));
  if (!db) return { userId, count: 0, stamp: '' };
  try {
    if (db.version === DISCARDED && !db.objectStoreNames.length) return resetWarning(userId, { version: DISCARDED, keys: [], revisions: [] });
    return resetWarning(userId, await localWork(db));
  } finally {
    db.close();
  }
}

/** Only a version change can wait for every writer and still cancel deletion after reading their edits. */
export async function discardReplica(userId: string, accept: (work: LocalWork) => boolean, blocked?: () => void): Promise<boolean> {
  let refused = false;
  let db: Db;
  try {
    db = await openDB<Schema>(dbNameFor(userId), DISCARDED, {
      blocked,
      async upgrade(copy, version, _next, tx) {
        tx.done.catch(() => {});
        try {
          if (!version || !accept(await readWork(version, tx))) {
            refused = true;
            tx.abort();
            return;
          }
          for (const store of Array.from(copy.objectStoreNames)) copy.deleteObjectStore(store);
        } catch {
          try { tx.abort(); } catch { /* Already aborted by IndexedDB. */ }
        }
      },
    });
  } catch (error) {
    if (refused) return false;
    throw error;
  }
  db.close();
  if (db.objectStoreNames.length) throw new Error('Cannot remove an unrecognized library');
  await deleteReplica(userId);
  return true;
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

export const RECENT_DOCUMENTS = 'recent-documents';

/** A local count of changed rows including deletions, independent of the server cursor. */
export interface RecentDocuments {
  total: number;
  ids: string[];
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
