import { openDB, type DBSchema, type IDBPDatabase } from 'idb';
import type { Document, Highlight, Subscription } from '../api/types.ts';
import type { Op } from '../sync/ops.ts';

export interface OutboxEntry {
  seq?: number;
  op: Op;
  /** Bumped when a later edit is folded into this entry, so an in-flight send does not delete it. */
  rev: number;
  queuedAt: number;
  /** Articles to read again after this is sent, because it may have lost for them. */
  reread?: string[];
}

export interface ContentRow {
  document_id: string;
  content_id: number;
  html: string;
  /** Image URLs inside the body, so eviction can drop them from the cache too. */
  images: string[];
  fetched_at: number;
  opened_at: number;
}

interface Schema extends DBSchema {
  documents: {
    key: string;
    value: Document;
    indexes: { 'by-location': [string, number]; 'by-subscription': [string, number] };
  };
  highlights: {
    key: string;
    value: Highlight;
    indexes: { 'by-document': string; 'by-time': number };
  };
  subscriptions: { key: string; value: Subscription };
  content: { key: string; value: ContentRow };
  outbox: { key: number; value: OutboxEntry };
  meta: { key: string; value: unknown };
}

export type Db = IDBPDatabase<Schema>;
export type StoreName = 'documents' | 'highlights' | 'subscriptions' | 'content' | 'outbox' | 'meta';

export const dbNameFor = (userId: string) => `doppio-${userId}`;

/**
 * Why the local copy cannot be used. `blocked` and `slow` may pass by themselves. `replaced` and
 * `closed` end a copy that was open.
 */
export type Trouble = 'blocked' | 'slow' | 'newer' | 'failed' | 'replaced' | 'closed';

const SLOW_MS = 8000;

/** Every version has to let go when a later one wants to upgrade, or that one never opens. */
export async function openReplica(userId: string, onTrouble: (t: Trouble) => void = () => {}): Promise<Db> {
  const slow = setTimeout(() => onTrouble('slow'), SLOW_MS);
  try {
    return await open(userId, onTrouble);
  } catch (e) {
    onTrouble((e as DOMException).name === 'VersionError' ? 'newer' : 'failed');
    throw e;
  } finally {
    clearTimeout(slow);
  }
}

function open(userId: string, onTrouble: (t: Trouble) => void): Promise<Db> {
  return openDB<Schema>(dbNameFor(userId), 1, {
    blocked: () => onTrouble('blocked'),
    blocking(_current, next, event) {
      (event.target as unknown as IDBDatabase).close();
      if (next !== null) onTrouble('replaced');
    },
    terminated: () => onTrouble('closed'),
    upgrade(db) {
      const docs = db.createObjectStore('documents', { keyPath: 'id' });
      docs.createIndex('by-location', ['location', 'sort_at']);
      docs.createIndex('by-subscription', ['subscription_id', 'sort_at']);
      const hls = db.createObjectStore('highlights', { keyPath: 'id' });
      hls.createIndex('by-document', 'document_id');
      hls.createIndex('by-time', 'highlighted_at');
      db.createObjectStore('subscriptions', { keyPath: 'id' });
      db.createObjectStore('content', { keyPath: 'document_id' });
      db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
      db.createObjectStore('meta');
    },
  });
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

/** A save or follow that finds the row already there gets another id. This is that id, or the same one. */
export async function replacementOf(db: Db, id: string): Promise<string> {
  return (await getMeta<string>(db, replacedBy(id))) ?? id;
}
