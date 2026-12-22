import { API_PREFIX, createApi, settle, withTimeout, type Api, type ApiFailure, type Patience } from '../api/client.ts';
import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { getMeta, type OutboxEntry } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { store, type Store } from '../lib/store.ts';
import { backoffMs, classify, type Outcome } from './classify.ts';
import { requestOf, touchesOf, type Op } from './ops.ts';
import type { Key } from './rows.ts';
import { adoptExisting, applyServer, sweepMissing } from './writes.ts';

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
  notice(message: string): void;
  now?(): number;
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
const REFETCH = 'refetch';
const PAGE = 500;
const RECHECKS = 6;

export function createEngine(deps: EngineDeps): Engine {
  const { replica: r } = deps;
  const now = deps.now ?? Date.now;
  const random = deps.random ?? Math.random;
  const recheckMs = deps.recheckMs ?? 1000;
  const halt = new AbortController();
  const request = withTimeout(deps.fetch, deps.patience, halt.signal);
  const api = createApi(request, deps.base);
  const status = store<SyncStatus>({ phase: 'idle', pending: 0, lastSyncedAt: null, ready: false });

  let running: Promise<void> | null = null;
  let again = false;
  let forceNext = false;
  let retryAt = 0;
  let attempt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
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

  async function send(op: Op): Promise<Outcome & { json?: unknown }> {
    const req = requestOf(op);
    try {
      const res = await request(
        new Request(`${deps.base}${API_PREFIX}${req.path}`, {
          method: req.method,
          headers: req.body === undefined ? {} : { 'content-type': 'application/json' },
          body: req.body === undefined ? undefined : JSON.stringify(req.body),
          credentials: 'same-origin',
        }),
      );
      const text = await res.text();
      let json: unknown;
      try {
        json = text ? JSON.parse(text) : undefined;
      } catch {
        json = undefined;
      }
      const retry = Number(res.headers.get('retry-after'));
      return {
        status: res.status,
        json,
        code: (json as { error?: { code?: never } } | undefined)?.error?.code,
        retryAfterMs: Number.isFinite(retry) && retry > 0 ? retry * 1000 : undefined,
      };
    } catch {
      return { status: 'network' };
    }
  }

  function scheduleRetry(afterMs: number | undefined) {
    const wait = backoffMs(attempt, afterMs, random());
    attempt += 1;
    retryAt = now() + wait;
    clearTimeout(timer);
    if (!stopped) timer = setTimeout(() => void cycle(), wait);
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
      );
      if (!page.ok) return null;
      all.push(...page.data.highlights);
      before = page.data.next ?? undefined;
    } while (before);
    return all;
  }

  /** Re-read rows whose request was dropped, so the screen shows what the server holds. */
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
      const doc = await settle<Document>(api.GET('/api/v1/documents/{id}', { params: { path: { id } } }));
      if (!doc.ok) {
        if (doc.failure.status === 404) await settleChange([{ type: 'document_deleted', id }]);
        else ok = false;
        continue;
      }
      const highlights = await highlightsOnServer(id);
      if (!highlights) {
        ok = false;
        continue;
      }
      const have = new Set(highlights.map((h) => h.id));
      const local = await r.db.getAllFromIndex('highlights', 'by-document', id);
      await settleChange([
        { type: 'document', document: doc.data },
        ...highlights.map((highlight) => ({ type: 'highlight' as const, highlight })),
        ...local.filter((h) => !have.has(h.id)).map((h) => ({ type: 'highlight_deleted' as const, id: h.id })),
      ]);
    }
    if (keys.some((k) => k.kind === 'subscription')) {
      const subs = await settle<Subscription[]>(api.GET('/api/v1/subscriptions'));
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

  async function settleRefetches(): Promise<void> {
    const keys = (await getMeta<Key[]>(r.db, REFETCH)) ?? [];
    if (keys.length && (await refetchTruth(keys))) await r.db.delete('meta', REFETCH);
  }

  /**
   * Update or remove an entry after its request was answered. An entry that was edited meanwhile
   * holds a newer request, so it always stays. Returns whether it was unedited.
   */
  async function finish(entry: OutboxEntry, then: 'remove' | 'keep', refetch: Key[] = []): Promise<boolean> {
    const tx = r.db.transaction(['outbox', 'meta'], 'readwrite');
    const outbox = tx.objectStore('outbox');
    const current = await outbox.get(entry.seq!);
    const unedited = current?.rev === entry.rev;
    if (current && then === 'keep') await outbox.put({ ...current, attempts: current.attempts + 1 });
    else if (current && !unedited) await outbox.put({ ...current, attempts: 0 });
    else if (current) await outbox.delete(entry.seq!);
    if (unedited && refetch.length) {
      const queued = ((await tx.objectStore('meta').get(REFETCH)) as Key[] | undefined) ?? [];
      await tx.objectStore('meta').put([...queued, ...refetch], REFETCH);
    }
    await tx.done;
    r.bus.emit(['outbox']);
    return unedited;
  }

  /** A save or a follow of something already there answers with the existing row, under its own id. */
  function existingRow(op: Op, json: unknown): { tempId: string; row: Change } | null {
    if (op.type !== 'saveDocument' && op.type !== 'putSubscription') return null;
    const found = json as Document | Subscription | undefined;
    if (!found?.id || found.id === op.id) return null;
    const row: Change =
      op.type === 'saveDocument'
        ? { type: 'document', document: found as Document }
        : { type: 'subscription', subscription: found as Subscription };
    return { tempId: op.id, row };
  }

  type Flow = 'done' | 'paused' | 'retry' | 'offline';

  async function flush(): Promise<Flow> {
    for (;;) {
      const first = await r.db.getAll('outbox', undefined, 1);
      const entry = first[0];
      if (!entry) return 'done';
      const outcome = await send(entry.op);
      if (stopped) return 'paused';
      const verdict = classify(entry.op, outcome);
      switch (verdict.kind) {
        case 'done': {
          const existing = existingRow(entry.op, outcome.json);
          if (existing) await adoptExisting(r, entry, existing.tempId, existing.row);
          else await finish(entry, 'remove');
          attempt = 0;
          break;
        }
        case 'pause':
          status.update((s) => ({ ...s, phase: 'signed-out' }));
          return 'paused';
        case 'drop': {
          if (!(await finish(entry, 'remove', touchesOf(entry.op)))) break;
          if (verdict.message) deps.notice(verdict.message);
          await settleRefetches();
          break;
        }
        case 'retry': {
          await finish(entry, 'keep');
          status.update((s) => ({ ...s, phase: verdict.offline ? 'offline' : 'retrying' }));
          scheduleRetry(verdict.afterMs);
          return verdict.offline ? 'offline' : 'retry';
        }
      }
    }
  }

  async function pull(): Promise<Flow> {
    let cursor = (await getMeta<number>(r.db, CURSOR)) ?? 0;
    type Seen = { documents: Set<string>; highlights: Set<string>; subscriptions: Set<string> };
    const fresh = (): Seen => ({ documents: new Set(), highlights: new Set(), subscriptions: new Set() });
    let boot: Seen | null = cursor === 0 ? fresh() : null;
    for (;;) {
      const res = await settle<{ changes: Change[]; cursor: number; has_more: boolean }>(
        api.GET('/api/v1/sync', { params: { query: { cursor, limit: PAGE } } }),
      );
      if (!res.ok) return failedPull(res.failure);
      const page = res.data;
      if (boot) {
        for (const c of page.changes) {
          if (c.type === 'document') boot.documents.add(c.document.id);
          else if (c.type === 'highlight') boot.highlights.add(c.highlight.id);
          else if (c.type === 'subscription') boot.subscriptions.add(c.subscription.id);
        }
      }
      const last = !page.has_more;
      await applyServer(r, page.changes, { cursor: boot ? undefined : page.cursor });
      noteUnfetched(page.changes);
      cursor = page.cursor;
      if (last) {
        if (boot) await sweepMissing(r, boot);
        await r.db.put('meta', cursor, CURSOR);
        if (boot) r.bus.emit(['first-sync']);
        return 'done';
      }
    }
  }

  async function failedPull(f: ApiFailure): Promise<Flow> {
    if (f.status === 410 || f.code === 'cursor_gone') {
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
    if (!force && now() < retryAt) return;
    status.update((s) => ({ ...s, phase: 'syncing' }));
    await refreshPending();
    const sent = await flush();
    if (sent === 'paused' || sent === 'offline') return refreshPending();
    await settleRefetches();
    const pulled = await pull();
    await refreshPending();
    if (pulled !== 'done' || sent !== 'done') return;
    retryAt = 0;
    status.update((s) => ({ ...s, phase: 'idle', lastSyncedAt: now(), ready: true }));
    recheckUnfetched();
    await deps.afterSync?.(api, r);
  }

  async function leader(fn: () => Promise<void>): Promise<void> {
    const locks = (globalThis.navigator as Navigator | undefined)?.locks;
    if (!locks) return fn();
    await locks.request(`doppio-sync-${r.userId}`, { ifAvailable: true }, async (lock) => {
      if (lock) await fn();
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
      clearTimeout(timer);
      clearTimeout(kickTimer);
      clearTimeout(recheckTimer);
      unsubscribeBus();
    },
  };
}
