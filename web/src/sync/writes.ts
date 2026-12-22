import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { REFETCH, replacedBy, type Db, type OutboxEntry } from '../replica/db.ts';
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

/** The same request, aimed at the real rows if it names temporary ones that were replaced. */
async function aimed(tx: Tx, op: Op): Promise<Op> {
  let out = op;
  for (const { id } of touchesOf(op)) {
    const real = (await tx.objectStore('meta').get(replacedBy(id))) as string | undefined;
    if (real) out = rewriteOp(out, id, real);
  }
  return out;
}

/**
 * Show the change now and queue its request, in one transaction. A crash cannot leave one
 * without the other.
 */
export async function enqueue(r: Replica, asked: Op[], now: number = Date.now()): Promise<void> {
  if (asked.length === 0) return;
  const tx = beginTx(r.db);
  const ops: Op[] = [];
  for (const op of asked) ops.push(await aimed(tx, op));
  const before = await loadRows(tx, ops.flatMap(touchesOf));
  const after = cloneRows(before);
  const outbox = tx.objectStore('outbox');
  for (const op of ops) {
    effectOf(after, op);
    const last = (await outbox.openCursor(null, 'prev'))?.value;
    if (last && isProgressOnly(op) && isProgressOnly(last.op) && last.op.id === op.id) {
      await outbox.put({ ...last, op: { ...last.op, body: { ...last.op.body, ...op.body } }, rev: last.rev + 1 });
    } else {
      await outbox.add({ op, rev: 0, queuedAt: now });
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

/** Replace rows by the server's, then put every pending request back on top of them. */
async function takeRows(tx: Tx, changes: Change[]): Promise<Set<Scope>> {
  const waiting = await pendingOps(tx);
  await noteHidden(tx, waiting, changes);
  const pending = waiting.map((e) => e.op);
  const before = await loadRows(tx, [...changes.map(keyOf), ...pending.flatMap(touchesOf)]);
  const after = cloneRows(before);
  for (const c of changes) applyChange(after, c);
  reapply(after, pending);
  return persist(tx, before, after);
}

/**
 * The answer to a read mark does not say which articles it lost for. If one of them changed on the
 * server while the mark waited, remember to read that article again once the mark is sent.
 */
async function noteHidden(tx: Tx, waiting: OutboxEntry[], changes: Change[]): Promise<void> {
  const changed = new Set(changes.flatMap((c) => (c.type === 'document' ? [c.document.id] : [])));
  for (const e of waiting) {
    if (e.op.type !== 'markSeen') continue;
    const hidden = e.op.body.ids.filter((id) => changed.has(id));
    if (hidden.length) await tx.objectStore('outbox').put({ ...e, reread: [...new Set([...(e.reread ?? []), ...hidden])] });
  }
}

export async function applyServer(r: Replica, changes: Change[], opts: ApplyOptions = {}): Promise<void> {
  const tx = beginTx(r.db);
  const scopes = await takeRows(tx, changes);
  if (opts.cursor !== undefined) await tx.objectStore('meta').put(opts.cursor, 'cursor');
  await tx.done;
  if (scopes.size) r.bus.emit([...scopes]);
}

/**
 * Take a request off the queue once it was answered, along with the row the server answered with.
 * That row counts even after a 200, because the change may have lost to a later one. An entry that
 * was edited meanwhile holds a newer request, so it stays. Returns whether it was unedited.
 */
export async function finishEntry(r: Replica, sent: OutboxEntry, answer: { row?: Change; refetch?: Key[] } = {}): Promise<boolean> {
  const tx = beginTx(r.db);
  const current = await tx.objectStore('outbox').get(sent.seq!);
  const unedited = current?.rev === sent.rev;
  if (unedited) {
    await tx.objectStore('outbox').delete(sent.seq!);
    const reread = (current.reread ?? []).map((id): Key => ({ kind: 'document', id }));
    const refetch = [...(answer.refetch ?? []), ...reread];
    if (refetch.length) {
      const queued = ((await tx.objectStore('meta').get(REFETCH)) as Key[] | undefined) ?? [];
      await tx.objectStore('meta').put([...queued, ...refetch], REFETCH);
    }
  }
  const scopes = answer.row ? await takeRows(tx, [answer.row]) : new Set<Scope>();
  await tx.done;
  r.bus.emit([...scopes, 'outbox']);
  return unedited;
}

/**
 * The temporary row and its highlights, if the person deleted it again before it was sent.
 * They took back their save or follow, so none of it may reach the row that was already there.
 */
function abandonedWith(tempId: string, waiting: Op[]): Set<string> {
  const deleted = waiting.some((op) => (op.type === 'deleteDocument' || op.type === 'deleteSubscription') && op.id === tempId);
  if (!deleted) return new Set();
  const highlights = waiting.flatMap((op) => (op.type === 'putHighlight' && op.body.document_id === tempId ? [op.id] : []));
  return new Set([tempId, ...highlights]);
}

/** The request without the parts that name one of these rows, or null if nothing is left. */
function withoutRows(op: Op, ids: ReadonlySet<string>): Op | null {
  if (!touchesOf(op).some((k) => ids.has(k.id))) return op;
  if (op.type !== 'markSeen') return null;
  const rest = op.body.ids.filter((id) => !ids.has(id));
  return rest.length ? { ...op, body: { ...op.body, ids: rest } } : null;
}

/**
 * A save or a follow returned a row that already existed. Replace the temporary row, repoint the
 * queue, and remember the real id for screens and edits that still hold the temporary one.
 */
export async function adoptExisting(r: Replica, finished: OutboxEntry, tempId: string, existing: Change): Promise<void> {
  const real = keyOf(existing);
  const tx = beginTx(r.db);
  const outbox = tx.objectStore('outbox');
  await outbox.delete(finished.seq!);
  await tx.objectStore('meta').put(real.id, replacedBy(tempId));
  const pending: Op[] = [];
  const waiting = await pendingOps(tx);
  const abandoned = abandonedWith(tempId, waiting.map((e) => e.op));
  for (const e of waiting) {
    const kept = withoutRows(e.op, abandoned);
    if (!kept) {
      await outbox.delete(e.seq!);
      continue;
    }
    const op = rewriteOp(kept, tempId, real.id);
    if (op !== e.op) await outbox.put({ ...e, op, rev: e.rev + 1 });
    pending.push(op);
  }
  const before = await loadRows(tx, [{ kind: real.kind, id: tempId }, real, ...pending.flatMap(touchesOf)]);
  const after = cloneRows(before);
  for (const [id, h] of after.highlights) if (h.document_id === tempId) after.highlights.set(id, { ...h, document_id: real.id });
  after.documents.delete(tempId);
  after.subscriptions.delete(tempId);
  applyChange(after, existing);
  reapply(after, pending);
  const scopes = await persist(tx, before, after);
  await tx.done;
  r.bus.emit([...scopes, 'outbox']);
}

/** Finish a fresh bootstrap: delete rows the server no longer has, except ones still waiting to be created. */
export async function sweepMissing(
  r: Replica,
  keep: { documents: Set<string>; highlights: Set<string>; subscriptions: Set<string> },
  cursor: number,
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
  await tx.objectStore('meta').put(cursor, 'cursor');
  await tx.done;
  if (scopes.size) r.bus.emit([...scopes]);
}
