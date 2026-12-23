import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { mergeNote } from '../lib/notes.ts';
import { currentId, REFETCH, replacedBy, type Db, type OutboxEntry } from '../replica/db.ts';
import type { Scope } from '../replica/events.ts';
import type { Replica } from '../replica/replica.ts';
import { effectOf, reapply, rewriteOp, touchesOf, type Op } from './ops.ts';
import { applyChange, cloneRows, keyOf, type Key, type Rows } from './rows.ts';

const STORES = ['documents', 'highlights', 'subscriptions', 'content', 'outbox', 'meta'] as const;

const beginTx = (db: Db) => db.transaction([...STORES], 'readwrite');
export type Tx = ReturnType<typeof beginTx>;

/**
 * Do all of `work` or none of it. Without the abort, IndexedDB would keep what was written before
 * an error, such as a queued request without the row it belongs to.
 */
async function inTx<T>(db: Db, work: (tx: Tx) => Promise<T>): Promise<T> {
  const tx = beginTx(db);
  tx.done.catch(() => {});
  try {
    const result = await work(tx);
    await tx.done;
    return result;
  } catch (e) {
    try {
      tx.abort();
    } catch {
      // It has already ended by itself.
    }
    throw e;
  }
}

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

const currentIdIn = (tx: Tx, id: string): Promise<string> => currentId((key) => tx.objectStore('meta').get(key), id);

/** The same request, aimed at the real rows if it names ones that were replaced. */
async function aimed(tx: Tx, op: Op): Promise<Op> {
  let out = op;
  for (const { id } of touchesOf(op)) {
    const real = await currentIdIn(tx, id);
    if (real !== id) out = rewriteOp(out, id, real);
  }
  return out;
}

async function queue(tx: Tx, asked: Op[], now: number): Promise<Set<Scope>> {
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
  return scopes;
}

/**
 * Show the change now and queue its request, in one transaction. A crash cannot leave one
 * without the other.
 */
export async function enqueue(r: Replica, asked: Op[], now: number = Date.now()): Promise<void> {
  if (asked.length === 0) return;
  const scopes = await inTx(r.db, (tx) => queue(tx, asked, now));
  r.bus.emit([...scopes]);
}

/**
 * Queue an edit of a note, unless it changes nothing. Returns the note as stored, merged with one
 * that arrived since `was`, or undefined if the highlight is gone.
 */
export async function enqueueNote(r: Replica, id: string, was: string, typed: string, now: number): Promise<string | undefined> {
  const { note, scopes } = await inTx(r.db, async (tx) => {
    const row = await tx.objectStore('highlights').get(await currentIdIn(tx, id));
    const note = row && mergeNote(row.note, was, typed);
    if (!row || note === row.note) return { note, scopes: new Set<Scope>() };
    return { note, scopes: await queue(tx, [{ type: 'patchHighlight', id: row.id, body: { note: typed, note_was: was, at: now } }], now) };
  });
  if (scopes.size) r.bus.emit([...scopes]);
  return note;
}

/**
 * The server has another note than the one this device made the highlight with. Add this one to it,
 * or the edit of it that waits already.
 */
export async function addNote(r: Replica, id: string, note: string, now: number): Promise<void> {
  const scopes = await inTx(r.db, async (tx) => {
    for (const e of await pendingOps(tx)) {
      if (e.op.type !== 'patchHighlight' || e.op.id !== id || e.op.body.note == null) continue;
      const op: Op = { ...e.op, body: { ...e.op.body, note_was: '' } };
      await tx.objectStore('outbox').put({ ...e, op, rev: e.rev + 1 });
      return new Set<Scope>(['outbox']);
    }
    return queue(tx, [{ type: 'patchHighlight', id, body: { note, note_was: '', at: now } }], now);
  });
  r.bus.emit([...scopes]);
}

/** Does a note on this highlight wait to be sent? */
const typedOn = (h: Highlight, waiting: OutboxEntry[]): boolean =>
  h.note !== '' && waiting.some((e) => e.op.type === 'patchHighlight' && e.op.id === h.id && e.op.body.note != null);

/** Gives the server a book from Kindle that it lost, or what it lost of one. */
export const returnOf = ({ id, title, author, tags, sort_at: at }: Document): Op => ({ type: 'returnBook', id, body: { title, author, tags, at } });

const createOf = ({ id, document_id, quote, anchor, note, color, tags, highlighted_at: at }: Highlight): Op => ({
  type: 'putHighlight',
  id,
  body: { document_id, quote, anchor, note, color, tags, at },
});

/**
 * Make this highlight again as this device shows it. The create replaces the queued edits, which
 * the row already holds.
 */
async function createAgain(tx: Tx, h: Highlight, waiting: OutboxEntry[], now: number): Promise<void> {
  const outbox = tx.objectStore('outbox');
  for (const e of waiting) if (e.op.type === 'patchHighlight' && e.op.id === h.id) await outbox.delete(e.seq!);
  await outbox.add({ op: createOf(h), rev: 0, queuedAt: now, ifDeleted: typedOn(h, waiting) ? 'returns' : 'stays' });
}

/**
 * The server came back from an older backup and Kindle was read again before this device was heard.
 * Such a row has the same id as the one here, without what the person did to it. Offer ours: the
 * server takes only what nobody touched there. Returns whether there was anything to offer.
 */
export async function keepOwn(r: Replica, changes: Change[], now: number): Promise<boolean> {
  const offered = await inTx(r.db, async (tx) => {
    const created = createdBy(await pendingOps(tx));
    let any = false;
    for (const change of changes) {
      if (change.type === 'document' && change.document.kind === 'book' && !change.document.tags.length) {
        const ours = await tx.objectStore('documents').get(change.document.id);
        if (!ours?.tags.length) continue;
        await tx.objectStore('outbox').add({ op: returnOf(ours), rev: 0, queuedAt: now });
        any = true;
      }
      if (change.type !== 'highlight' || change.highlight.source !== 'kindle' || created.has(change.highlight.id)) continue;
      const theirs = change.highlight;
      const ours = await tx.objectStore('highlights').get(theirs.id);
      if (!ours || (ours.note === theirs.note && ours.color === theirs.color && ours.tags.join('\n') === theirs.tags.join('\n'))) continue;
      await tx.objectStore('outbox').add({ op: createOf(ours), rev: 0, queuedAt: now, ifDeleted: 'stays' });
      any = true;
    }
    return any;
  });
  if (offered) r.bus.emit(['outbox']);
  return offered;
}

const createdBy = (waiting: OutboxEntry[]): Set<string> =>
  new Set(waiting.flatMap((e) => (e.op.type === 'putHighlight' ? [e.op.id] : [])));

/**
 * The server does not have this highlight. If a note was typed on it here, queue it as a create.
 * Returns whether it was.
 */
export async function returnHighlight(r: Replica, id: string, now: number): Promise<boolean> {
  const made = await inTx(r.db, async (tx) => {
    const h = await tx.objectStore('highlights').get(id);
    const waiting = await pendingOps(tx);
    if (!h || !typedOn(h, waiting)) return false;
    await createAgain(tx, h, waiting, now);
    return true;
  });
  if (made) r.bus.emit(['outbox']);
  return made;
}

/** The server will not take a deleted id again, so this create and everything behind it get a new one. */
export async function renewHighlight(r: Replica, seq: number, id: string): Promise<void> {
  await inTx(r.db, async (tx) => {
    const outbox = tx.objectStore('outbox');
    const entry = await outbox.get(seq);
    const create = entry?.op;
    if (!entry || create?.type !== 'putHighlight') return;
    const old = create.id;
    await outbox.put({ ...entry, op: { ...create, id }, rev: entry.rev + 1, ifDeleted: undefined });
    for (const e of await pendingOps(tx)) {
      const op = rewriteOp(e.op, old, id);
      if (op !== e.op) await outbox.put({ ...e, op, rev: e.rev + 1 });
    }
    await tx.objectStore('meta').put(id, replacedBy(old));
    const highlights = tx.objectStore('highlights');
    const row = await highlights.get(old);
    if (!row) return;
    await highlights.delete(old);
    await highlights.put({ ...row, id });
  });
  r.bus.emit(['highlights', 'outbox']);
}

export interface ApplyOptions {
  /** Store this as the new sync cursor, in the same transaction. */
  cursor?: number;
}

/**
 * A note typed here outlives the deletion of its highlight elsewhere. A highlight that is still to
 * be created does so anyway.
 */
async function keepTyped(tx: Tx, changes: Change[]): Promise<void> {
  const gone = new Set(changes.flatMap((c) => (c.type === 'highlight_deleted' || c.type === 'document_deleted' ? [c.id] : [])));
  if (!gone.size) return;
  const waiting = await pendingOps(tx);
  const created = createdBy(waiting);
  const edited = new Set(waiting.flatMap((e) => (e.op.type === 'patchHighlight' ? [e.op.id] : [])));
  for (const id of edited) {
    const h = await tx.objectStore('highlights').get(id);
    if (!h || created.has(id) || !typedOn(h, waiting)) continue;
    if (gone.has(id) || gone.has(h.document_id)) await createAgain(tx, h, waiting, Date.now());
  }
}

/** Replace rows by the server's, then put every pending request back on top of them. */
async function takeRows(tx: Tx, changes: Change[]): Promise<Set<Scope>> {
  await keepTyped(tx, changes);
  const pending = (await pendingOps(tx)).map((e) => e.op);
  const before = await loadRows(tx, [...changes.map(keyOf), ...pending.flatMap(touchesOf)]);
  const after = cloneRows(before);
  for (const c of changes) applyChange(after, c);
  reapply(after, pending, changes.flatMap((c) => (c.type === 'highlight' ? [c.highlight.id] : [])));
  return persist(tx, before, after);
}

export async function applyServer(r: Replica, changes: Change[], opts: ApplyOptions = {}): Promise<void> {
  const scopes = await inTx(r.db, async (tx) => {
    const scopes = await takeRows(tx, changes);
    if (opts.cursor !== undefined) await tx.objectStore('meta').put(opts.cursor, 'cursor');
    return scopes;
  });
  if (scopes.size) r.bus.emit([...scopes]);
}

/**
 * Take a request off the queue once it was answered, along with the row the server answered with.
 * That row counts even after a 200, because the change may have lost to a later one. An entry that
 * was edited meanwhile holds a newer request, so it stays. Returns whether it was unedited.
 */
export async function finishEntry(r: Replica, sent: OutboxEntry, answer: { row?: Change; refetch?: Key[] } = {}): Promise<boolean> {
  const { unedited, scopes } = await inTx(r.db, async (tx) => {
    const current = await tx.objectStore('outbox').get(sent.seq!);
    const unedited = current?.rev === sent.rev;
    if (unedited) {
      await tx.objectStore('outbox').delete(sent.seq!);
      if (answer.refetch?.length) {
        const queued = ((await tx.objectStore('meta').get(REFETCH)) as Key[] | undefined) ?? [];
        await tx.objectStore('meta').put([...queued, ...answer.refetch], REFETCH);
      }
    }
    const scopes = answer.row ? await takeRows(tx, [answer.row]) : new Set<Scope>();
    return { unedited, scopes };
  });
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
 * A save or a follow returned a row that already existed. Take the request off the queue if it was
 * on it, replace the temporary row, repoint the queue, and remember the real id for screens and
 * edits that still hold the temporary one.
 */
export async function adoptExisting(r: Replica, finished: OutboxEntry | null, tempId: string, existing: Change): Promise<void> {
  const real = keyOf(existing);
  const scopes = await inTx(r.db, async (tx) => {
    const outbox = tx.objectStore('outbox');
    if (finished) await outbox.delete(finished.seq!);
    await tx.objectStore('meta').put(real.id, replacedBy(tempId));
    await tx.objectStore('meta').delete(replacedBy(real.id));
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
    return persist(tx, before, after);
  });
  r.bus.emit([...scopes, 'outbox']);
}

/**
 * Finish a fresh bootstrap: delete rows the server no longer has, except ones still waiting to be
 * created. Highlights are never just deleted. A restored backup may be older than they are, so they
 * are queued to be made again, and the server knows which ones a person deleted. Returns whether
 * there are any.
 */
export async function sweepMissing(
  r: Replica,
  keep: { documents: Set<string>; highlights: Set<string>; subscriptions: Set<string> },
  cursor: number,
  now: number,
): Promise<boolean> {
  const { scopes, again } = await inTx(r.db, async (tx) => {
    const waiting = await pendingOps(tx);
    const created = createdBy(waiting);
    const missing = (await tx.objectStore('highlights').getAll()).filter((h) => !keep.highlights.has(h.id) && !created.has(h.id));
    for (const h of missing) await createAgain(tx, h, waiting, now);
    const pending = (await pendingOps(tx)).flatMap((e) => touchesOf(e.op));
    for (const k of pending) {
      if (k.kind === 'document') keep.documents.add(k.id);
      if (k.kind === 'highlight') keep.highlights.add(k.id);
      if (k.kind === 'subscription') keep.subscriptions.add(k.id);
    }
    const scopes = new Set<Scope>(missing.length ? ['outbox'] : []);
    for (const id of await tx.objectStore('documents').getAllKeys()) {
      if (!keep.documents.has(id)) {
        await tx.objectStore('documents').delete(id);
        await tx.objectStore('content').delete(id);
        scopes.add('documents');
        scopes.add('content');
      }
    }
    for (const id of await tx.objectStore('subscriptions').getAllKeys()) {
      if (!keep.subscriptions.has(id)) {
        await tx.objectStore('subscriptions').delete(id);
        scopes.add('subscriptions');
      }
    }
    await tx.objectStore('meta').put(cursor, 'cursor');
    return { scopes, again: missing.length > 0 };
  });
  if (scopes.size) r.bus.emit([...scopes]);
  return again;
}
