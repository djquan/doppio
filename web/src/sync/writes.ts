import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { alreadyInArticle, fromKindle } from '../lib/highlight.ts';
import { mergeNote } from '../lib/notes.ts';
import { pageKey } from '../lib/page-key.ts';
import { same } from '../lib/same.ts';
import { countDocument, emptyCounts } from '../replica/counts.ts';
import { currentId, RECENT_DOCUMENTS, REFETCH, replacedBy, type Db, type OutboxEntry, type RecentDocuments } from '../replica/db.ts';
import type { Scope } from '../replica/events.ts';
import { lookupChanged, lookupFor } from '../replica/lookup.ts';
import type { Replica } from '../replica/replica.ts';
import { effectOf, foldProgress, isProgressOnly, reapply, rewriteOp, touchesOf, type Op } from './ops.ts';
import { applyChange, cloneRows, keyOf, type Key, type Rows } from './rows.ts';

const STORES = ['documents', 'highlights', 'subscriptions', 'content', 'contentInfo', 'outbox', 'meta', 'counts', 'lookup', 'pins', 'recovered'] as const;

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

/** A page of time-ordered IDs often covers an empty or contiguous range. Check in this
 * transaction and cap the probe in case the page spans the whole library. */
async function existing<T>(store: {
  getAllKeys(range: IDBKeyRange, limit: number): Promise<string[]>;
  getAll(range: IDBKeyRange): Promise<T[]>;
  get(id: string): Promise<T | undefined>;
}, ids: Set<string>) {
  const keys = [...ids];
  if (keys.length >= 32) {
    keys.sort();
    const range = IDBKeyRange.bound(keys[0]!, keys[keys.length - 1]!);
    const present = await store.getAllKeys(range, keys.length + 1);
    if (!present.length) return [];
    if (present.every((id) => ids.has(id))) return store.getAll(range);
  }
  return Promise.all(keys.map((id) => store.get(id)));
}

async function loadRows(tx: Tx, keys: Iterable<Key>, withHighlights: string[] = []): Promise<Rows> {
  const ids: Record<Key['kind'], Set<string>> = { document: new Set(), highlight: new Set(), subscription: new Set() };
  for (const k of keys) ids[k.kind].add(k.id);
  const documents = tx.objectStore('documents');
  const highlights = tx.objectStore('highlights');
  const subscriptions = tx.objectStore('subscriptions');
  const [ds, of, hs, ss] = await Promise.all([
    existing(documents, ids.document),
    Promise.all(withHighlights.map((id) => highlights.index('by-document').getAll(id))),
    existing(highlights, ids.highlight),
    existing(subscriptions, ids.subscription),
  ]);
  const byId = <T extends { id: string }>(rows: (T | undefined)[]) => new Map(rows.flatMap((row) => (row ? [[row.id, row] as const] : [])));
  return { documents: byId(ds), highlights: byId([...of.flat(), ...hs]), subscriptions: byId(ss) };
}

async function updateCounts(tx: Tx, scopes: Set<Scope>, before: Iterable<Document>, after: Iterable<Document>) {
  const store = tx.objectStore('counts');
  const counts = (await store.get('unseen')) ?? emptyCounts();
  const next = { ...counts, bySubscription: { ...counts.bySubscription } };
  for (const doc of before) countDocument(next, doc, -1);
  for (const doc of after) countDocument(next, doc, 1);
  if (!same(counts, next)) {
    await store.put(next, 'unseen');
    scopes.add('counts');
  }
}

/** A tab can miss notifications. Keep enough IDs for small updates, then fall back to a full list. */
async function recordDocuments(tx: Tx, ids: string[]) {
  if (!ids.length) return;
  const meta = tx.objectStore('meta');
  const previous = (await meta.get(RECENT_DOCUMENTS)) as RecentDocuments | undefined;
  const recent: RecentDocuments = {
    total: (previous?.total ?? 0) + ids.length,
    ids: [...(previous?.ids ?? []), ...ids].slice(-128),
  };
  await meta.put(recent, RECENT_DOCUMENTS);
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
    const changed = [...a].filter(([id, row]) => !same(b.get(id), row));
    const gone = [...b.keys()].filter((id) => !a.has(id));
    if (changed.length || gone.length) scopes.add(scope);
    const writes = [...changed.map(([, row]) => os.put(row)), ...gone.map((id) => os.delete(id))];
    if (store === 'documents') {
      const lookup = tx.objectStore('lookup');
      writes.push(recordDocuments(tx, [...gone, ...changed.map(([id]) => id)]));
      for (const [id] of changed) {
        const doc = after.documents.get(id)!;
        if (lookupChanged(before.documents.get(id), doc)) writes.push(lookup.put(lookupFor(doc), id));
      }
      for (const id of gone) writes.push(lookup.delete(id));
    }
    await Promise.all(writes);
  };
  await sync('documents', before.documents, after.documents, 'documents');
  if (scopes.has('documents')) await updateCounts(tx, scopes, before.documents.values(), after.documents.values());
  await sync('highlights', before.highlights, after.highlights, 'highlights');
  await sync('subscriptions', before.subscriptions, after.subscriptions, 'subscriptions');
  for (const id of before.documents.keys()) {
    if (after.documents.has(id)) continue;
    await Promise.all([tx.objectStore('content').delete(id), tx.objectStore('contentInfo').delete(id), tx.objectStore('pins').delete(id)]);
    scopes.add('pins');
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

const currentIdIn = (tx: Tx, id: string): Promise<string> => currentId((key) => tx.objectStore('meta').get(key), id);

export type PinStatus = 'ready' | 'waiting' | 'removed' | 'gone';

export type PinBatch = { id: string; added: string[]; waiting: number; unavailable: number };

export async function pinSelected(r: Replica, ids: string[], batchId: string): Promise<PinBatch> {
  const batch = await inTx(r.db, async (tx) => {
    const real = new Set(await Promise.all(ids.map((id) => currentIdIn(tx, id))));
    const pins = tx.objectStore('pins');
    const result: PinBatch = { id: batchId, added: [], waiting: 0, unavailable: 0 };
    const rows = await Promise.all([...real].map(async (id) => {
      const [doc, pinned, info] = await Promise.all([
        tx.objectStore('documents').get(id), pins.get(id), tx.objectStore('contentInfo').get(id),
      ]);
      return { doc, pinned, info };
    }));
    const writes = [];
    for (const { doc, pinned, info } of rows) {
      if (pinned) continue;
      if (!doc || doc.content_state === 'none' || fromKindle(doc) || (doc.kind === 'pdf' && !doc.word_count)) {
        result.unavailable++;
        continue;
      }
      result.added.push(doc.id);
      if (!info || info.content_id !== doc.content_id) result.waiting++;
      writes.push(pins.put(batchId, doc.id));
    }
    await Promise.all(writes);
    return result;
  });
  if (batch.added.length) r.bus.emit(['pins']);
  return batch;
}

export async function undoPins(r: Replica, batch: PinBatch): Promise<number> {
  const removed = await inTx(r.db, async (tx) => {
    const pins = tx.objectStore('pins');
    const ids = new Set(await Promise.all(batch.added.map((id) => currentIdIn(tx, id))));
    const changed = await Promise.all([...ids].map(async (id) => {
      if (await pins.get(id) !== batch.id) return false;
      await pins.delete(id);
      return true;
    }));
    return changed.filter(Boolean).length;
  });
  if (removed) r.bus.emit(['pins']);
  return removed;
}

/** A pin belongs to this account on this device and never goes into the outbox. */
export async function pinOffline(r: Replica, id: string, keep: boolean | 'pages'): Promise<PinStatus> {
  const status = await inTx<PinStatus>(r.db, async (tx) => {
    const real = await currentIdIn(tx, id);
    const pins = tx.objectStore('pins');
    if (!keep) {
      await pins.delete(real);
      return 'removed';
    }
    const doc = await tx.objectStore('documents').get(real);
    if (!doc || doc.content_state === 'none' || (keep === 'pages' && doc.kind !== 'pdf')) return 'gone';
    if (keep === 'pages') await pins.put({ pages: true }, real);
    else if (typeof await pins.get(real) !== 'object') await pins.put(true, real);
    const cached = await tx.objectStore('contentInfo').get(real);
    return cached?.content_id === doc.content_id ? 'ready' : 'waiting';
  });
  if (status !== 'gone') r.bus.emit(['pins']);
  return status;
}

/** The same request, aimed at the real rows if it names ones that were replaced. */
async function aimed(tx: Tx, op: Op): Promise<Op> {
  let out = op;
  for (const { id } of touchesOf(op)) {
    const real = await currentIdIn(tx, id);
    if (real !== id) out = rewriteOp(out, id, real);
  }
  return out;
}

async function queue(tx: Tx, asked: Op[]): Promise<Set<Scope>> {
  const ops = await Promise.all(asked.map((op) => aimed(tx, op)));
  const before = await loadRows(tx, ops.flatMap(touchesOf), deletedDocuments(ops));
  return applyAndQueue(tx, before, ops);
}

async function applyAndQueue(tx: Tx, before: Rows, ops: Op[]): Promise<Set<Scope>> {
  const after = cloneRows(before);
  const outbox = tx.objectStore('outbox');
  for (const op of ops) {
    effectOf(after, op);
    const last = isProgressOnly(op) ? (await outbox.openCursor(null, 'prev'))?.value : undefined;
    if (last && isProgressOnly(op) && isProgressOnly(last.op) && last.op.id === op.id) {
      const body = foldProgress(last.op.body, op.body, after.documents.get(op.id)?.kind === 'article');
      if (body) {
        await outbox.put({ ...last, op: { ...op, body }, rev: last.rev + 1 });
        continue;
      }
    }
    await outbox.add({ op, rev: 0 });
  }
  const scopes = await persist(tx, before, after);
  scopes.add('outbox');
  return scopes;
}

/** Compute a batch against the latest rows in the same transaction that queues it. */
export async function editSelection(
  r: Replica, ids: string[], plan: (doc: Document, selectedId: string) => Extract<Op, { type: 'patchDocument' }>['body'] | null,
): Promise<Document[]> {
  const changed: Document[] = [];
  const scopes = await inTx(r.db, async (tx) => {
    const current = await Promise.all(ids.map((id) => currentIdIn(tx, id)));
    const selected = new Map(current.map((id, i) => [id, ids[i]!]));
    const rows = await loadRows(tx, current.map((id) => ({ kind: 'document', id })));
    const ops: Op[] = [];
    for (const doc of rows.documents.values()) {
      if (fromKindle(doc)) continue;
      const body = plan(doc, selected.get(doc.id)!);
      if (body) {
        changed.push(doc);
        ops.push({ type: 'patchDocument', id: doc.id, body });
      }
    }
    return ops.length ? applyAndQueue(tx, rows, ops) : null;
  });
  if (scopes) r.bus.emit([...scopes]);
  return changed;
}

/**
 * Show the change now and queue its request, in one transaction. A crash cannot leave one
 * without the other.
 */
export async function enqueue(r: Replica, asked: Op[]): Promise<void> {
  if (asked.length === 0) return;
  const scopes = await inTx(r.db, (tx) => queue(tx, asked));
  r.bus.emit([...scopes]);
}

const deletedDocuments = (ops: Op[]) => ops.flatMap((op) => op.type === 'deleteDocument' ? [op.id] : []);

/** Decide the move in the save transaction. The server leaves an existing page where it is. */
export async function enqueueSave(r: Replica, save: Extract<Op, { type: 'saveDocument' }>): Promise<void> {
  const scopes = await inTx(r.db, async (tx) => {
    const { url, at, location } = save.body;
    const key = await tx.objectStore('lookup').index('by-page').getKey(pageKey(url));
    const had = key === undefined ? undefined : await tx.objectStore('documents').get(key);
    const ops: Op[] = [save];
    if (had && had.location !== location) ops.push({ type: 'patchDocument', id: save.id, body: { location, at } });
    return queue(tx, ops);
  });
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
    return { note, scopes: await queue(tx, [{ type: 'patchHighlight', id: row.id, body: { note: typed, note_was: was, at: now } }]) };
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
    return queue(tx, [{ type: 'patchHighlight', id, body: { note, note_was: '', at: now } }]);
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

export const reviewPatch = (id: string, at: number, days?: number | null): Op => ({
  type: 'patchHighlight', id, body: { reviewed_at: at, at, ...(days == null ? {} : { review_interval_days: days }) },
});

/** Restoring a copy is explicit. Keep the original until the person clears it, even after a successful sync. */
export async function restoreRecovered(r: Replica, article: string, key: number, id: string, at: number) {
  const result = await inTx(r.db, async (tx) => {
    const doc = await tx.objectStore('documents').get(await currentIdIn(tx, article));
    if (!doc || fromKindle(doc)) return 'missing';
    const copy = await tx.objectStore('recovered').get(key);
    if (!copy || !copy.quote.trim()) return 'unavailable';
    const marks = await tx.objectStore('highlights').index('by-document').getAll(doc.id);
    if (alreadyInArticle(marks, copy)) return 'duplicate';
    const { quote, note, tags, color } = copy;
    return queue(tx, [{ type: 'putHighlight', id, body: { document_id: doc.id, quote, note, tags, color, at, anchor: null } }]);
  });
  if (typeof result === 'string') return result;
  r.bus.emit([...result]);
  return 'restored';
}

/** Snapshot the last committed note in the same transaction that removes it. */
export async function removeHighlight(r: Replica, id: string): Promise<Highlight | undefined> {
  const result = await inTx(r.db, async (tx) => {
    const real = await currentIdIn(tx, id);
    const mark = await tx.objectStore('highlights').get(real);
    if (!mark) return;
    return { mark, scopes: await queue(tx, [{ type: 'deleteHighlight', id: real }]) };
  });
  if (result) r.bus.emit([...result.scopes]);
  return result?.mark;
}

/** Deleted IDs stay tombstoned. Refuse to bring a missing article back with the highlight. */
export async function restoreHighlight(r: Replica, mark: Highlight, id: string): Promise<boolean> {
  if (mark.source !== 'doppio') return false;
  const scopes = await inTx(r.db, async (tx) => {
    const doc = await currentIdIn(tx, mark.document_id);
    if (!await tx.objectStore('documents').getKey(doc)) return;
    if (await tx.objectStore('highlights').getKey(await currentIdIn(tx, mark.id))) return;
    const ops = [createOf({ ...mark, document_id: doc, id })];
    if (mark.reviewed_at != null) ops.push(reviewPatch(id, mark.reviewed_at, mark.review_interval_days));
    return queue(tx, ops);
  });
  if (scopes) r.bus.emit([...scopes]);
  return !!scopes;
}

/**
 * Make this highlight again as this device shows it. The create replaces the queued edits, which
 * the row already holds. Only a patch can carry the review time.
 */
async function createAgain(tx: Tx, h: Highlight, waiting: OutboxEntry[]): Promise<void> {
  const outbox = tx.objectStore('outbox');
  for (const e of waiting) if (e.op.type === 'patchHighlight' && e.op.id === h.id) await outbox.delete(e.seq!);
  await outbox.add({ op: createOf(h), rev: 0, ifDeleted: typedOn(h, waiting) ? 'returns' : 'stays' });
  if (h.reviewed_at != null) await outbox.add({ op: reviewPatch(h.id, h.reviewed_at, h.review_interval_days), rev: 0 });
}

type Recovery = 'reviews' | 'restored';

/** A newer review always counts. Only a confirmed restore warrants offering old Kindle edits. */
function recover(changes: Change[], before: Rows, pending: Op[], mode: Recovery): OutboxEntry[] {
  const reviewing = new Set(pending.flatMap((op) => (op.type === 'patchHighlight' && op.body.reviewed_at != null ? [op.id] : [])));
  const creating = new Set(pending.flatMap((op) => (op.type === 'putHighlight' ? [op.id] : [])));
  const books = new Set(pending.flatMap((op) => (op.type === 'returnBook' ? [op.id] : [])));
  const offers: OutboxEntry[] = [];
  for (const change of changes) {
    if (mode === 'restored' && change.type === 'document' && fromKindle(change.document) && !change.document.tags.length) {
      const ours = before.documents.get(change.document.id);
      if (ours?.tags.length && !books.has(ours.id)) offers.push({ op: returnOf(ours), rev: 0 });
    }
    if (change.type !== 'highlight') continue;
    const theirs = change.highlight;
    const ours = before.highlights.get(theirs.id);
    if (!ours) continue;
    if (
      mode === 'restored' &&
      theirs.source === 'kindle' &&
      !creating.has(theirs.id) &&
      (ours.note !== theirs.note || ours.color !== theirs.color || !same(ours.tags, theirs.tags))
    ) {
      offers.push({ op: createOf(ours), rev: 0, ifDeleted: 'stays' });
    }
    if (ours.reviewed_at != null && ours.reviewed_at > (theirs.reviewed_at ?? -1) && !reviewing.has(ours.id)) {
      offers.push({ op: reviewPatch(ours.id, ours.reviewed_at, ours.review_interval_days), rev: 0 });
    }
  }
  return offers;
}

const createdBy = (waiting: OutboxEntry[]): Set<string> =>
  new Set(waiting.flatMap((e) => (e.op.type === 'putHighlight' ? [e.op.id] : [])));

/**
 * The server does not have this highlight. If a note was typed on it here, queue it as a create.
 * Returns whether it was.
 */
export async function returnHighlight(r: Replica, id: string): Promise<boolean> {
  const made = await inTx(r.db, async (tx) => {
    const h = await tx.objectStore('highlights').get(id);
    const waiting = await pendingOps(tx);
    if (!h || !typedOn(h, waiting)) return false;
    await createAgain(tx, h, waiting);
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
  recovery?: Recovery;
}

/**
 * A note typed here outlives the deletion of its highlight elsewhere. A highlight that is still to
 * be created does so anyway.
 */
async function keepTyped(tx: Tx, documents: Set<string>, highlights: Set<string>): Promise<void> {
  if (!documents.size && !highlights.size) return;
  const waiting = await pendingOps(tx);
  const created = createdBy(waiting);
  const edited = new Set(waiting.flatMap(({ op }) => (op.type === 'patchHighlight' && op.body.note != null ? [op.id] : [])));
  for (const id of edited) {
    if (created.has(id) || (!documents.size && !highlights.has(id))) continue;
    const h = await tx.objectStore('highlights').get(id);
    if (h?.note && (highlights.has(id) || documents.has(h.document_id))) await createAgain(tx, h, waiting);
  }
}

/**
 * The requests that say something about the rows the server sent, in order, and the rows it takes to
 * apply them again. All others are left alone, or sending a queue would get slower with its square.
 */
function waitingOn(changes: Change[], pending: Op[]): { ops: Op[]; keys: Key[] } {
  const keys = changes.map(keyOf);
  const ids = new Set(keys.map((k) => k.id));
  const articles = new Set(changes.flatMap((c) => (c.type === 'highlight' ? [c.highlight.document_id] : [])));
  const ops = pending.filter((op) => {
    if (op.type === 'deleteDocument' && articles.has(op.id)) return true;
    if (!touchesOf(op).some((k) => ids.has(k.id))) return false;
    if (op.type === 'putHighlight') {
      // It may appear only now that its article is here, and then its edits belong on it.
      ids.add(op.id);
      keys.push(...touchesOf(op));
    }
    return true;
  });
  return { ops, keys };
}

/** Replace rows by the server's, then put the requests that wait on them back on top. */
async function takeRows(tx: Tx, changes: Change[], recovery?: Recovery): Promise<Set<Scope>> {
  const removed = changes.flatMap((c) => c.type === 'document_deleted' ? [c.id] : []);
  const deletedMarks = changes.flatMap((c) => c.type === 'highlight_deleted' ? [c.id] : []);
  await keepTyped(tx, new Set(removed), new Set(deletedMarks));
  const { ops, keys } = waitingOn(changes, (await pendingOps(tx)).map((e) => e.op));
  const before = await loadRows(tx, keys, [...removed, ...deletedDocuments(ops)]);
  const offers = recovery ? recover(changes, before, ops, recovery) : [];
  for (const entry of offers) {
    await tx.objectStore('outbox').add(entry);
    ops.push(entry.op);
  }
  const after = cloneRows(before);
  for (const c of changes) applyChange(after, c);
  reapply(after, ops, changes.flatMap((c) => (c.type === 'highlight' ? [c.highlight.id] : [])));
  const scopes = await persist(tx, before, after);
  if (offers.length) scopes.add('outbox');
  return scopes;
}

/** Store the changes and return whether there is anything to send back. */
export async function applyServer(r: Replica, changes: Change[], opts: ApplyOptions = {}): Promise<boolean> {
  const scopes = await inTx(r.db, async (tx) => {
    const scopes = await takeRows(tx, changes, opts.recovery);
    if (opts.cursor !== undefined) await tx.objectStore('meta').put(opts.cursor, 'cursor');
    return scopes;
  });
  if (scopes.size) r.bus.emit([...scopes]);
  return scopes.has('outbox');
}

/** A refetch can race a local highlight. Only a sync tombstone proves the article was deleted. */
export async function forgetIfUnmarked(r: Replica, id: string) {
  const scopes = await inTx(r.db, async (tx) => {
    if (await tx.objectStore('highlights').index('by-document').getKey(id)) return;
    return takeRows(tx, [{ type: 'document_deleted', id }]);
  });
  if (scopes?.size) r.bus.emit([...scopes]);
}

/** Remember rows that this device may show wrongly, until the server was asked for them. */
async function askAgainFor(tx: Tx, keys: Key[]): Promise<void> {
  const asked = ((await tx.objectStore('meta').get(REFETCH)) as Key[] | undefined) ?? [];
  await tx.objectStore('meta').put([...asked, ...keys], REFETCH);
}

/**
 * Take a request off the queue once it was answered, along with the row the server answered with.
 * That row counts even after a 200, because the change may have lost to a later one. An entry that
 * was edited meanwhile holds a newer request, so it stays.
 */
export async function finishEntry(r: Replica, sent: OutboxEntry, answer: { row?: Change; refetch?: Key[] } = {}) {
  const { unedited, scopes } = await inTx(r.db, async (tx) => {
    const current = await tx.objectStore('outbox').get(sent.seq!);
    const unedited = current?.rev === sent.rev;
    if (unedited) {
      await tx.objectStore('outbox').delete(sent.seq!);
      if (answer.refetch?.length) await askAgainFor(tx, answer.refetch);
    }
    // A queued edit may reach a restored server before the first pull. Accept the server's
    // timestamp when answering a review itself, since it can correct a clock that ran fast.
    const edit = sent.op.type === 'patchHighlight' && sent.op.body.reviewed_at == null;
    // A restored server can lack the uploaded file. Keep the latest local selection and note,
    // except when accepting a deletion or when a newer edit is already bringing the mark back.
    const refused = unedited && sent.op.type === 'putHighlight' && sent.ifDeleted !== 'stays' && answer.row?.type === 'highlight_deleted'
      ? await tx.objectStore('highlights').get(sent.op.id) : undefined;
    const scopes = answer.row ? await takeRows(tx, [answer.row], edit ? 'reviews' : undefined) : new Set<Scope>();
    if (refused && !(await tx.objectStore('highlights').getKey(refused.id))) {
      const { document_id, quote, note, color, tags } = refused;
      const title = (await tx.objectStore('documents').get(document_id))?.title ?? '';
      await tx.objectStore('recovered').add({ title, quote, note, color, tags });
      scopes.add('recovered');
    }
    return { unedited, scopes };
  });
  r.bus.emit([...scopes, 'outbox']);
  return { unedited, recovered: scopes.has('recovered') };
}

const deletes = (op: Op, id: string): boolean => (op.type === 'deleteDocument' || op.type === 'deleteSubscription') && op.id === id;

/**
 * The temporary row and its highlights, if the person deleted it again before it was sent.
 * They took back their save or follow, so none of it may reach the row that was already there.
 */
function abandonedWith(tempId: string, waiting: Op[]): Set<string> {
  if (!waiting.some((op) => deletes(op, tempId))) return new Set();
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
 * edits that still hold the temporary one. A deletion of that row that was asked for before is off,
 * because the person wants it again. This device has dropped its highlights, so they are read anew.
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
      if (finished && e.seq! < finished.seq! && deletes(e.op, real.id)) {
        await outbox.delete(e.seq!);
        await askAgainFor(tx, [real]);
        continue;
      }
      const kept = withoutRows(e.op, abandoned);
      if (!kept) {
        await outbox.delete(e.seq!);
        continue;
      }
      const op = rewriteOp(kept, tempId, real.id);
      if (op !== e.op) await outbox.put({ ...e, op, rev: e.rev + 1 });
      pending.push(op);
    }
    const { ops, keys } = waitingOn([existing], pending);
    const before = await loadRows(tx, [{ kind: real.kind, id: tempId }, ...keys], [tempId, ...deletedDocuments(ops)]);
    const after = cloneRows(before);
    for (const [id, h] of after.highlights) if (h.document_id === tempId) after.highlights.set(id, { ...h, document_id: real.id });
    after.documents.delete(tempId);
    after.subscriptions.delete(tempId);
    applyChange(after, existing);
    reapply(after, ops);
    const pins = tx.objectStore('pins');
    if (real.kind === 'document' && after.documents.has(real.id)) {
      const pin = await pins.get(tempId);
      if (pin && !await pins.get(real.id)) await pins.put(pin, real.id);
    }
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
): Promise<boolean> {
  const { scopes, again } = await inTx(r.db, async (tx) => {
    const waiting = await pendingOps(tx);
    const created = createdBy(waiting);
    const highlights = tx.objectStore('highlights');
    const ids = (await highlights.getAllKeys()).filter((id) => !keep.highlights.has(id) && !created.has(id));
    const missing: Highlight[] = [];
    for (let i = 0; i < ids.length; i += 512) {
      const batch = await existing(highlights, new Set(ids.slice(i, i + 512)));
      for (const h of batch) if (h) missing.push(h);
    }
    // Kindle can import a missing book before its highlights are sent. They would then
    // succeed without a 404, so offer the book's tags before sending any highlights.
    const lost = new Set(missing.map((h) => h.document_id).filter((id) => !keep.documents.has(id)));
    for (const { op } of waiting) if (op.type === 'returnBook') lost.delete(op.id);
    const documents = await Promise.all([...lost].map((id) => tx.objectStore('documents').get(id)));
    for (const book of documents) {
      if (book?.tags.length && fromKindle(book)) await tx.objectStore('outbox').add({ op: returnOf(book), rev: 0 });
    }
    for (const h of missing) await createAgain(tx, h, waiting);
    const pending = (await pendingOps(tx)).flatMap((e) => touchesOf(e.op));
    for (const k of pending) {
      if (k.kind === 'document') keep.documents.add(k.id);
      if (k.kind === 'highlight') keep.highlights.add(k.id);
      if (k.kind === 'subscription') keep.subscriptions.add(k.id);
    }
    const scopes = new Set<Scope>(missing.length ? ['outbox'] : []);
    const docs = tx.objectStore('documents');
    const gone = (await docs.getAllKeys()).filter((id) => !keep.documents.has(id));
    await recordDocuments(tx, gone);
    for (let i = 0; i < gone.length; i += 512) {
      const batch = gone.slice(i, i + 512);
      const removed = await Promise.all(batch.map((id) => docs.get(id)));
      await updateCounts(tx, scopes, removed.filter((doc) => doc !== undefined), []);
      const content = tx.objectStore('content');
      const info = tx.objectStore('contentInfo');
      const lookup = tx.objectStore('lookup');
      const pins = tx.objectStore('pins');
      await Promise.all(batch.flatMap((id) => [docs.delete(id), content.delete(id), info.delete(id), lookup.delete(id), pins.delete(id)]));
      scopes.add('pins');
      scopes.add('documents');
      scopes.add('content');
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
