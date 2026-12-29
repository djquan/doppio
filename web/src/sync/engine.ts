import { API_PREFIX, createApi, isNotFound, settle, withTimeout, type Api, type ApiFailure, type Patience, type Result } from '../api/client.ts';
import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { getMeta, REFETCH, type OutboxEntry } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { clip, MAX } from '../lib/limits.ts';
import { store, type Store } from '../lib/store.ts';
import { fromKindle } from '../lib/highlight.ts';
import { uuidv7 } from '../lib/uuid.ts';
import { backoffMs, classify, type Verdict } from './classify.ts';
import { answerOf, DOCUMENT, requestOf, touchesOf, type Op } from './ops.ts';
import { isKnown, keyOf, type Key } from './rows.ts';
import { addNote, adoptExisting, applyServer, finishEntry, renewHighlight, returnOf, returnHighlight, sweepMissing } from './writes.ts';

export interface SyncStatus {
  phase: 'idle' | 'syncing' | 'offline' | 'retrying' | 'signed-out';
  pending: number;
  lastSyncedAt: number | null;
  /** The first full download has finished. */
  ready: boolean;
}

export interface EngineDeps {
  replica: Replica;
  fetch: typeof fetch;
  base: string;
  /** `note` is a text of the person's that has no place to stay. */
  notice(message: string, note?: string): void;
  random?(): number;
  patience?: Patience;
  /** Milliseconds before the first new look at a page the server is still fetching. */
  recheckMs?: number;
  /** Runs after a clean pull, still holding the leader lock. */
  afterSync?(api: Api, r: Replica): Promise<void>;
}

export interface Engine {
  status: Store<SyncStatus>;
  api: Api;
  /** Send the outbox, pull changes, then prefetch. Several callers fold into one run. */
  cycle(opts?: { force?: boolean }): Promise<void>;
  /** Run again soon, after a local change. */
  kick(): void;
  stop(): void;
}

const CURSOR = 'cursor';
/** The full download follows a restore of the server, not a first start. */
const RESTORED = 'restored';
const PAGE = 500;
const RECHECKS = 6;
const FAILURES = 5;

export function createEngine(deps: EngineDeps): Engine {
  const { replica: r } = deps;
  const random = deps.random ?? Math.random;
  const recheckMs = deps.recheckMs ?? 1000;
  const halt = new AbortController();
  const request = withTimeout(deps.fetch, deps.patience, halt.signal);
  const api = createApi(request, deps.base);
  const status = store<SyncStatus>({ phase: 'idle', pending: 0, lastSyncedAt: null, ready: false });

  let running: Promise<void> | null = null;
  let again = false;
  let forceNext = false;
  let attempt = 0;
  /** Set while the engine waits before it tries again. */
  let retryTimer: ReturnType<typeof setTimeout> | undefined;
  let kickTimer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;

  const refreshPending = async () => {
    const pending = await r.db.count('outbox');
    status.update((s) => ({ ...s, pending }));
  };
  const unsubscribeBus = r.bus.listen((scopes) => {
    if (scopes.includes('outbox')) void refreshPending();
    if (scopes.includes('first-sync')) status.update((s) => ({ ...s, ready: true }));
  });

  function send(op: Op): Promise<Result<unknown>> {
    const { method, path, body } = requestOf(op);
    const call = async () => {
      const response = await request(
        new Request(`${deps.base}${API_PREFIX}${path}`, {
          method,
          headers: body === undefined ? {} : { 'content-type': 'application/json' },
          body: body === undefined ? undefined : JSON.stringify(body),
          credentials: 'same-origin',
        }),
      );
      const text = await response.text();
      const json: unknown = text ? JSON.parse(text) : undefined;
      return response.ok ? { data: json, response } : { error: json, response };
    };
    return settle(call(), answerOf(op));
  }

  function cancelRetry() {
    clearTimeout(retryTimer);
    retryTimer = undefined;
  }

  function scheduleRetry(afterMs: number | undefined) {
    cancelRetry();
    if (stopped) return;
    const retry = () => {
      retryTimer = undefined;
      void cycle();
    };
    retryTimer = setTimeout(retry, backoffMs(attempt, afterMs, random()));
    attempt += 1;
  }

  /** Pages the server was still fetching at the last pull, and how often that was checked. */
  const unfetched = new Set<string>();
  let rechecks = 0;
  let recheckTimer: ReturnType<typeof setTimeout> | undefined;

  function noteUnfetched(changes: Change[]) {
    for (const c of changes) {
      if (c.type === 'document_deleted') unfetched.delete(c.id);
      if (c.type !== 'document') continue;
      if (c.document.content_state !== 'pending') unfetched.delete(c.document.id);
      else if (!unfetched.has(c.document.id)) {
        unfetched.add(c.document.id);
        rechecks = 0;
      }
    }
  }

  /** Most pages arrive within seconds. After about a minute the regular sync is soon enough. */
  function recheckUnfetched() {
    clearTimeout(recheckTimer);
    if (stopped || unfetched.size === 0 || rechecks >= RECHECKS) return;
    recheckTimer = setTimeout(() => {
      rechecks += 1;
      void cycle();
    }, recheckMs * 2 ** rechecks);
  }

  async function highlightsOnServer(documentId: string): Promise<Highlight[] | null> {
    const all: Highlight[] = [];
    let before: string | undefined;
    do {
      const page = await settle<{ highlights: Highlight[]; next?: string | null }>(
        api.GET('/api/v1/highlights', { params: { query: { document_id: documentId, limit: 200, before } } }),
        { highlights: 'list' },
      );
      if (!page.ok) return null;
      all.push(...page.data.highlights);
      before = page.data.next ?? undefined;
    } while (before);
    return all;
  }

  /**
   * Re-read rows whose request was dropped, so the screen shows what the server holds. A highlight
   * that was on the server and is missing now stays until the pull says why, because it may be
   * newer than a restored backup.
   */
  async function refetchTruth(keys: Key[]): Promise<boolean> {
    let ok = true;
    const docIds = new Set<string>();
    for (const k of keys) {
      if (k.kind === 'highlight') {
        const h = await r.db.get('highlights', k.id);
        if (h) docIds.add(h.document_id);
      } else if (k.kind === 'document') docIds.add(k.id);
    }
    const settleChange = async (changes: Change[]) => applyServer(r, changes);
    for (const id of docIds) {
      const doc = await settle<Document>(api.GET('/api/v1/documents/{id}', { params: { path: { id } } }), DOCUMENT);
      if (!doc.ok) {
        if (!isNotFound(doc.failure)) ok = false;
        else if (!(await hadHighlights(id))) await settleChange([{ type: 'document_deleted', id }]);
        continue;
      }
      const highlights = await highlightsOnServer(id);
      if (!highlights) {
        ok = false;
        continue;
      }
      await settleChange([
        { type: 'document', document: doc.data },
        ...highlights.map((highlight) => ({ type: 'highlight' as const, highlight })),
      ]);
    }
    if (keys.some((k) => k.kind === 'subscription')) {
      const subs = await settle<Subscription[]>(api.GET('/api/v1/subscriptions'), 'list');
      if (!subs.ok) ok = false;
      else {
        const have = new Set(subs.data.map((s) => s.id));
        const wanted = new Set(keys.filter((k) => k.kind === 'subscription').map((k) => k.id));
        await settleChange([
          ...subs.data.filter((s) => wanted.has(s.id)).map((subscription) => ({ type: 'subscription' as const, subscription })),
          ...[...wanted].filter((id) => !have.has(id)).map((id) => ({ type: 'subscription_deleted' as const, id })),
        ]);
      }
    }
    return ok;
  }

  /** Does this device show highlights on the article that the server had before? */
  async function hadHighlights(documentId: string): Promise<boolean> {
    const queued = await r.db.getAll('outbox');
    const local = await r.db.getAllFromIndex('highlights', 'by-document', documentId);
    return local.some((h) => !queued.some((e) => e.op.type === 'putHighlight' && e.op.id === h.id));
  }

  async function settleRefetches(): Promise<void> {
    const keys = (await getMeta<Key[]>(r.db, REFETCH)) ?? [];
    if (keys.length && (await refetchTruth(keys))) await r.db.delete('meta', REFETCH);
  }

  /** The row a request was answered with. */
  function rowIn(op: Op, data: unknown): Change | undefined {
    switch (op.type) {
      case 'saveDocument':
      case 'returnBook':
      case 'patchDocument':
        return { type: 'document', document: data as Document };
      case 'putHighlight':
      case 'patchHighlight':
        return { type: 'highlight', highlight: data as Highlight };
      case 'putSubscription':
      case 'patchSubscription':
        return { type: 'subscription', subscription: data as Subscription };
      default:
        return undefined;
    }
  }

  /** A save or a follow of something already there answers with the existing row, under its own id. */
  async function take(entry: OutboxEntry, data: unknown): Promise<void> {
    const { op } = entry;
    const row = rowIn(op, data);
    const creates = op.type === 'saveDocument' || op.type === 'putSubscription';
    if (row && creates && keyOf(row).id !== op.id) return adoptExisting(r, entry, op.id, row);
    if (op.type === 'putHighlight' && entry.ifDeleted && op.body.note && op.body.note !== (data as Highlight).note) {
      // Another device made it again first, with the note it had.
      await addNote(r, op.id, op.body.note, Date.now());
    }
    await finishEntry(r, entry, { row });
  }

  /** A note wins over the deletion of its highlight elsewhere. Returns whether there is something else to send. */
  async function returnTyped({ op, seq, ifDeleted }: OutboxEntry): Promise<boolean> {
    if (op.type === 'patchHighlight') return returnHighlight(r, op.id);
    if (op.type !== 'putHighlight' || ifDeleted !== 'returns') return false;
    await renewHighlight(r, seq!, uuidv7(Date.now()));
    return true;
  }

  const noteIn = (op: Op): string | undefined =>
    op.type === 'putHighlight' || op.type === 'patchHighlight' ? op.body.note || undefined : undefined;

  /** The article to save again before giving up on this request: one that a queued highlight needs. */
  async function neededArticle(op: Op): Promise<Document | undefined> {
    if (op.type !== 'putHighlight' && op.type !== 'patchDocument') return undefined;
    const id = op.type === 'putHighlight' ? op.body.document_id : op.id;
    const queued = await r.db.getAll('outbox');
    if (!queued.some((e) => e.op.type === 'putHighlight' && e.op.body.document_id === id)) return undefined;
    const article = await r.db.get('documents', id);
    return article?.url || fromKindle(article) ? article : undefined;
  }

  /**
   * The server does not know an article that is about to be highlighted. That happens after an older
   * backup was restored. Save the article again by its address, or give a book back. Returns why that
   * failed, or null.
   */
  async function saveAgain(article: Document): Promise<ApiFailure | null> {
    const { id, url, title, location, tags, sort_at: at } = article;
    const place = location === 'feed' ? undefined : location;
    const save: Op = url
      ? { type: 'saveDocument', id, body: { url, title: clip(title, MAX.saveTitle), location: place, tags, at } }
      : returnOf(article);
    // Its own time, so that the changes still queued are later than it.
    const answer = await send(save);
    if (!answer.ok) return answer.failure;
    const row = rowIn(save, answer.data)!;
    if (keyOf(row).id === id) await applyServer(r, [row]);
    else await adoptExisting(r, null, id, row);
    return null;
  }

  type Flow = 'done' | 'paused' | 'retry' | 'offline';

  /** Where the last attempt broke off because too many requests failed. The next one starts behind it. */
  let brokeOffAt = 0;

  /**
   * The first request behind `seq` that may go now, or else the first of all. One that `failed`
   * may not, and neither may any that has an earlier one on the same row in front of it.
   */
  async function nextAfter(seq: number, failed: ReadonlySet<number>): Promise<OutboxEntry | undefined> {
    if (seq === 0 && !failed.size) return (await r.db.getAll('outbox', undefined, 1))[0];
    const earlier = new Set<string>();
    let first: OutboxEntry | undefined;
    for (const entry of await r.db.getAll('outbox')) {
      const ids = touchesOf(entry.op).map((k) => k.id);
      if (!failed.has(entry.seq!) && !ids.some((id) => earlier.has(id))) {
        if (entry.seq! > seq) return entry;
        first ??= entry;
      }
      for (const id of ids) earlier.add(id);
    }
    return first;
  }

  /**
   * Send the outbox in order. A change that Doppio fails on is never dropped. It stays queued, along
   * with every later change to the same rows, and the changes to other rows go ahead. When several
   * in a row fail, the trouble may be the server and not a change, so the rest waits. The next
   * attempt starts with that rest, or a few bad changes in front would block it for ever.
   */
  async function flush(): Promise<Flow> {
    const failed = new Set<number>();
    /** Articles that were saved again, and whether the server has or had them. */
    const savedAgain = new Map<string, boolean>();
    let after = brokeOffAt;
    let failures = 0;
    let retryAfterMs: number | undefined;
    while (failures < FAILURES) {
      const entry = await nextAfter(after, failed);
      if (!entry) break;
      const answer = await send(entry.op);
      if (stopped) return 'paused';
      let verdict: Verdict = answer.ok ? { kind: 'done' } : classify(entry.op, answer.failure);
      if (!answer.ok && isNotFound(answer.failure)) {
        const article = await neededArticle(entry.op);
        if (article && !savedAgain.has(article.id)) {
          const failure = await saveAgain(article);
          if (stopped) return 'paused';
          savedAgain.set(article.id, !failure || isNotFound(failure));
          if (!failure) continue;
          const why = classify(entry.op, failure);
          if (why.kind !== 'drop') verdict = why;
        }
        if (verdict.kind === 'drop' && (await returnTyped(entry))) continue;
      }
      switch (verdict.kind) {
        case 'done': {
          if (answer.ok) await take(entry, answer.data);
          else await finishEntry(r, entry);
          attempt = failures = 0;
          break;
        }
        case 'pause':
          status.update((s) => ({ ...s, phase: 'signed-out' }));
          return 'paused';
        case 'drop': {
          const { op } = entry;
          const row: Change | undefined = op.type === 'putHighlight' ? { type: 'highlight_deleted', id: op.id } : undefined;
          if (!(await finishEntry(r, entry, { row, refetch: touchesOf(op) }))) break;
          // The server knows the article, so it refused the highlight because a person deleted it.
          const wasDeleted = entry.ifDeleted === 'stays' && op.type === 'putHighlight' && savedAgain.get(op.body.document_id);
          if (!wasDeleted) deps.notice(verdict.message, noteIn(op));
          await settleRefetches();
          break;
        }
        case 'retry': {
          if (verdict.offline || !verdict.thisChange) {
            status.update((s) => ({ ...s, phase: verdict.offline ? 'offline' : 'retrying' }));
            scheduleRetry(verdict.afterMs);
            return verdict.offline ? 'offline' : 'retry';
          }
          failures += 1;
          retryAfterMs = Math.max(retryAfterMs ?? 0, verdict.afterMs ?? 0);
          after = entry.seq!;
          failed.add(after);
        }
      }
    }
    brokeOffAt = failures < FAILURES ? 0 : after;
    if (!failed.size) return 'done';
    status.update((s) => ({ ...s, phase: 'retrying' }));
    scheduleRetry(retryAfterMs);
    return 'retry';
  }

  async function pull(): Promise<Flow> {
    let cursor = (await getMeta<number>(r.db, CURSOR)) ?? 0;
    type Seen = { documents: Set<string>; highlights: Set<string>; subscriptions: Set<string> };
    const fresh = (): Seen => ({ documents: new Set(), highlights: new Set(), subscriptions: new Set() });
    const boot: Seen | null = cursor === 0 ? fresh() : null;
    /** A device that starts over must hear what was deleted meanwhile. An empty one has none of it. */
    const isEmpty = boot && !(await r.db.count('documents')) && !(await r.db.count('highlights')) && !(await r.db.count('subscriptions'));
    let bootstrap_rev: number | undefined;
    const restored = boot !== null && ((await getMeta<boolean>(r.db, RESTORED)) ?? false);
    const recovery = restored ? 'restored' : boot && !isEmpty ? 'reviews' : undefined;
    for (;;) {
      const res = await settle<{ changes: Change[]; cursor: number; has_more: boolean; rev: number }>(
        api.GET('/api/v1/sync', { params: { query: { cursor, limit: PAGE, bootstrap_rev } } }),
        { changes: 'list', cursor: 'number', has_more: 'boolean' },
      );
      if (!res.ok) return failedPull(res.failure);
      if (isEmpty) bootstrap_rev ??= res.data.rev;
      const page = { ...res.data, changes: res.data.changes.filter(isKnown) };
      if (boot) {
        for (const c of page.changes) {
          if (c.type === 'document') boot.documents.add(c.document.id);
          else if (c.type === 'highlight') boot.highlights.add(c.highlight.id);
          else if (c.type === 'subscription') boot.subscriptions.add(c.subscription.id);
        }
      }
      const last = !page.has_more;
      // The cursor is only ever written along with the rows it stands for.
      if (await applyServer(r, page.changes, { cursor: boot ? undefined : page.cursor, recovery })) again = true;
      noteUnfetched(page.changes);
      cursor = page.cursor;
      if (last) {
        if (boot && (await sweepMissing(r, boot, cursor))) again = true;
        if (restored) await r.db.delete('meta', RESTORED);
        if (boot) r.bus.emit(['first-sync']);
        return 'done';
      }
    }
  }

  async function failedPull(f: ApiFailure): Promise<Flow> {
    if (f.code === 'cursor_gone') {
      await r.db.put('meta', true, RESTORED);
      await r.db.put('meta', 0, CURSOR);
      return pull();
    }
    if (f.status === 401) {
      status.update((s) => ({ ...s, phase: 'signed-out' }));
      return 'paused';
    }
    status.update((s) => ({ ...s, phase: f.status === 'network' ? 'offline' : 'retrying' }));
    scheduleRetry(f.retryAfterMs);
    return f.status === 'network' ? 'offline' : 'retry';
  }

  async function once(force: boolean): Promise<void> {
    if (!force && retryTimer) return;
    // Only the tab that got the lock can take over the pending flush.
    clearTimeout(kickTimer);
    status.update((s) => ({ ...s, phase: 'syncing' }));
    await refreshPending();
    const sent = await flush();
    if (sent === 'paused' || sent === 'offline') return refreshPending();
    await settleRefetches();
    const pulled = await pull();
    await refreshPending();
    if (pulled !== 'done') return;
    if (sent === 'done') {
      cancelRetry();
      attempt = 0;
      // Another tab leaves what it queued meanwhile to this one.
      if (status.get().pending > 0) again = true;
    }
    status.update((s) => ({ ...s, phase: sent === 'done' ? 'idle' : 'retrying', lastSyncedAt: Date.now(), ready: true }));
    recheckUnfetched();
    await deps.afterSync?.(api, r);
  }

  async function leader(fn: () => Promise<void>): Promise<void> {
    const locks = (globalThis.navigator as Navigator | undefined)?.locks;
    if (!locks) return fn();
    const name = `doppio-sync-${r.userId}`;
    await locks.request(name, { ifAvailable: true }, async (lock) => {
      if (lock) return fn();
      if (status.get().ready) return;

      // A tab with no library would otherwise wait up to a minute if the downloader closes.
      await locks.request(name, { signal: halt.signal }, async () => {
        if (stopped || status.get().ready) return;
        if ((await getMeta<number>(r.db, CURSOR)) === undefined) return fn();
        status.update((s) => ({ ...s, ready: true }));
      });
    });
  }

  function cycle(opts: { force?: boolean } = {}): Promise<void> {
    if (stopped) return Promise.resolve();
    forceNext ||= !!opts.force;
    if (running) {
      again = true;
      return running;
    }
    running = (async () => {
      try {
        do {
          again = false;
          const force = forceNext;
          forceNext = false;
          try {
            await leader(() => once(force));
          } catch (e) {
            if (stopped) return;
            console.error('sync cycle failed', e);
            status.update((s) => ({ ...s, phase: 'retrying' }));
            scheduleRetry(undefined);
          }
        } while (again && !stopped);
      } finally {
        running = null;
      }
    })();
    return running;
  }

  void getMeta<number>(r.db, CURSOR).then((c) => {
    if (c !== undefined) status.update((s) => ({ ...s, ready: true }));
  });
  void refreshPending();

  return {
    status,
    api,
    cycle,
    kick() {
      clearTimeout(kickTimer);
      kickTimer = setTimeout(() => void cycle(), 250);
    },
    stop() {
      stopped = true;
      halt.abort();
      cancelRetry();
      clearTimeout(kickTimer);
      clearTimeout(recheckTimer);
      unsubscribeBus();
    },
  };
}
