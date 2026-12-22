import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import type { Db, OutboxEntry } from '../replica/db.ts';
import type { Scope } from '../replica/events.ts';
import type { Replica } from '../replica/replica.ts';
import { effectOf, reapply, rewriteOp, touchesOf, type Op } from './ops.ts';
import { applyChange, cloneRows, keyOf, type Key, type Rows } from './rows.ts';

const STORES = ['documents', 'highlights', 'subscriptions', 'content', 'outbox', 'meta'] as const;

export const beginTx = (db: Db) => db.transaction([...STORES], 'readwrite');
export type Tx = ReturnType<typeof beginTx>;

async function loadRows(tx: Tx, keys: Iterable<Key>): Promise<Rows> {
  const rows: Rows = { documents: new Map(), highlights: new Map(), subscriptions: new Map() };
  const seen = new Set<string>();
  for (const k of keys) {
    const tag = `${k.kind}:${k.id}`;
    if (seen.has(tag)) continue;
    seen.add(tag);
    if (k.kind === 'document') {
      const d = await tx.objectStore('documents').get(k.id);
      if (d) rows.documents.set(d.id, d);
      for (const h of await tx.objectStore('highlights').index('by-document').getAll(k.id)) rows.highlights.set(h.id, h);
    } else if (k.kind === 'highlight') {
      const h = await tx.objectStore('highlights').get(k.id);
      if (h) rows.highlights.set(h.id, h);
    } else {
      const s = await tx.objectStore('subscriptions').get(k.id);
      if (s) rows.subscriptions.set(s.id, s);
    }
  }
  return rows;
}

/** Write what differs between two working sets. A document that vanished takes its highlights and body along. */
async function persist(tx: Tx, before: Rows, after: Rows): Promise<Set<Scope>> {
  const scopes = new Set<Scope>();
  const sync = async <T extends Document | Highlight | Subscription>(
    store: 'documents' | 'highlights' | 'subscriptions',
    b: Map<string, T>,
    a: Map<string, T>,
    scope: Scope,
  ) => {
    const os = tx.objectStore(store) as unknown as {
      put(v: T): Promise<unknown>;
      delete(id: string): Promise<unknown>;
    };
    for (const [id, row] of a) {
      if (b.get(id) !== row) {
        await os.put(row);
        scopes.add(scope);
      }
    }
    for (const id of b.keys()) {
      if (!a.has(id)) {
        await os.delete(id);
        scopes.add(scope);
      }
    }
  };
  await sync('documents', before.documents, after.documents, 'documents');
  await sync('highlights', before.highlights, after.highlights, 'highlights');
  await sync('subscriptions', before.subscriptions, after.subscriptions, 'subscriptions');
  for (const id of before.documents.keys()) {
    if (after.documents.has(id)) continue;
    await tx.objectStore('content').delete(id);
    scopes.add('content');
    const orphans = await tx.objectStore('highlights').index('by-document').getAllKeys(id);
    for (const hid of orphans) await tx.objectStore('highlights').delete(hid);
    if (orphans.length) scopes.add('highlights');
  }
  return scopes;
}

export async function pendingOps(tx: Tx): Promise<OutboxEntry[]> {
  return tx.objectStore('outbox').getAll();
}

function isProgressOnly(op: Op): op is Extract<Op, { type: 'patchDocument' }> {
  if (op.type !== 'patchDocument') return false;
  const { at: _at, progress, ...rest } = op.body;
  return progress !== undefined && Object.values(rest).every((v) => v === undefined);
}

/**
 * Show the change now and queue its request, in one transaction. A crash cannot leave one
 * without the other.
 */
export async function enqueue(r: Replica, ops: Op[], now: number = Date.now()): Promise<void> {
  if (ops.length === 0) return;
  const tx = beginTx(r.db);
  const before = await loadRows(tx, ops.flatMap(touchesOf));
  const after = cloneRows(before);
  const outbox = tx.objectStore('outbox');
  for (const op of ops) {
    effectOf(after, op);
    const last = (await outbox.openCursor(null, 'prev'))?.value;
    if (last && isProgressOnly(op) && isProgressOnly(last.op) && last.op.id === op.id) {
      await outbox.put({ ...last, op: { ...last.op, body: { ...last.op.body, ...op.body } }, rev: last.rev + 1 });
    } else {
      await outbox.add({ op, attempts: 0, rev: 0, queuedAt: now });
    }
  }
  const scopes = await persist(tx, before, after);
  scopes.add('outbox');
  await tx.done;
  r.bus.emit([...scopes]);
}

export interface ApplyOptions {
  /** Store this as the new sync cursor, in the same transaction. */
  cursor?: number;
}

/** Take the server's word, then put every pending request back on top of it. */
export async function applyServer(r: Replica, changes: Change[], opts: ApplyOptions = {}): Promise<void> {
  const tx = beginTx(r.db);
  const pending = (await pendingOps(tx)).map((e) => e.op);
  const keys = [...changes.map(keyOf), ...pending.flatMap(touchesOf)];
  const before = await loadRows(tx, keys);
  const after = cloneRows(before);
  for (const c of changes) applyChange(after, c);
  reapply(after, pending);
  const scopes = await persist(tx, before, after);
  if (opts.cursor !== undefined) await tx.objectStore('meta').put(opts.cursor, 'cursor');
  await tx.done;
  if (scopes.size) r.bus.emit([...scopes]);
}

/** A save returned an existing document. Replace the temporary row and repoint the queue. */
export async function adoptExistingDocument(
  r: Replica,
  tempId: string,
  existing: Document,
  finished: OutboxEntry,
): Promise<void> {
  const tx = beginTx(r.db);
  const outbox = tx.objectStore('outbox');
  for (const e of await outbox.getAll()) {
    if (e.seq === finished.seq) continue;
    const op = rewriteOp(e.op, tempId, existing.id);
    if (op !== e.op) await outbox.put({ ...e, op, rev: e.rev + 1 });
  }
  const highlights = tx.objectStore('highlights');
  for (const h of await highlights.index('by-document').getAll(tempId)) {
    await highlights.put({ ...h, document_id: existing.id });
  }
  await tx.objectStore('documents').delete(tempId);
  await tx.objectStore('documents').put(existing);
  await tx.objectStore('content').delete(tempId);
  await outbox.delete(finished.seq!);
  await tx.done;
  r.bus.emit(['documents', 'highlights', 'outbox']);
}

/** Delete a rows the server no longer has after a fresh bootstrap, except ones still waiting to be created. */
export async function sweepMissing(
  r: Replica,
  keep: { documents: Set<string>; highlights: Set<string>; subscriptions: Set<string> },
): Promise<void> {
  const tx = beginTx(r.db);
  const pending = (await pendingOps(tx)).flatMap((e) => touchesOf(e.op));
  for (const k of pending) {
    if (k.kind === 'document') keep.documents.add(k.id);
    if (k.kind === 'highlight') keep.highlights.add(k.id);
    if (k.kind === 'subscription') keep.subscriptions.add(k.id);
  }
  const scopes = new Set<Scope>();
  for (const id of await tx.objectStore('documents').getAllKeys()) {
    if (!keep.documents.has(id)) {
      await tx.objectStore('documents').delete(id);
      await tx.objectStore('content').delete(id);
      scopes.add('documents');
      scopes.add('content');
    }
  }
  for (const id of await tx.objectStore('highlights').getAllKeys()) {
    if (!keep.highlights.has(id)) {
      await tx.objectStore('highlights').delete(id);
      scopes.add('highlights');
    }
  }
  for (const id of await tx.objectStore('subscriptions').getAllKeys()) {
    if (!keep.subscriptions.has(id)) {
      await tx.objectStore('subscriptions').delete(id);
      scopes.add('subscriptions');
    }
  }
  await tx.done;
  if (scopes.size) r.bus.emit([...scopes]);
}
