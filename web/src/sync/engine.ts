import { API_PREFIX, createApi, settle, type Api, type ApiFailure } from '../api/client.ts';
import type { Change, Document, Highlight, Subscription } from '../api/types.ts';
import { getMeta } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { store, type Store } from '../lib/store.ts';
import { backoffMs, classify, type Outcome } from './classify.ts';
import { requestOf, touchesOf, type Op } from './ops.ts';
import type { Key } from './rows.ts';
import { adoptExistingDocument, applyServer, sweepMissing } from './writes.ts';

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

export function createEngine(deps: EngineDeps): Engine {
  const { replica: r } = deps;
  const now = deps.now ?? Date.now;
  const random = deps.random ?? Math.random;
  const api = createApi(deps.fetch, deps.base);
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
  });

  async function send(op: Op): Promise<Outcome & { json?: unknown }> {
    const req = requestOf(op);
    try {
      const res = await deps.fetch(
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
      const hs = await settle<{ highlights: Highlight[] }>(
        api.GET('/api/v1/highlights', { params: { query: { document_id: id, limit: 200 } } }),
      );
      if (!hs.ok) {
        ok = false;
        continue;
      }
      const have = new Set(hs.data.highlights.map((h) => h.id));
      const local = await r.db.getAllFromIndex('highlights', 'by-document', id);
      await settleChange([
        { type: 'document', document: doc.data },
        ...hs.data.highlights.map((highlight) => ({ type: 'highlight' as const, highlight })),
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

  async function settleRefetches(extra: Key[] = []): Promise<void> {
    const queued = (await getMeta<Key[]>(r.db, REFETCH)) ?? [];
    const keys = [...queued, ...extra];
    if (keys.length === 0) return;
    const ok = await refetchTruth(keys);
    if (ok) await r.db.delete('meta', REFETCH);
    else await r.db.put('meta', keys, REFETCH);
  }

  type Flow = 'done' | 'paused' | 'retry' | 'offline';

  async function flush(): Promise<Flow> {
    for (;;) {
      const first = await r.db.getAll('outbox', undefined, 1);
      const entry = first[0];
      if (!entry) return 'done';
      const outcome = await send(entry.op);
      const verdict = classify(entry.op, outcome);
      switch (verdict.kind) {
        case 'done': {
          const json = (outcome as { json?: unknown }).json as Document | undefined;
          if (entry.op.type === 'saveDocument' && json && json.id && json.id !== entry.op.id) {
            await adoptExistingDocument(r, entry.op.id, json, entry);
          } else {
            const tx = r.db.transaction('outbox', 'readwrite');
            const current = await tx.store.get(entry.seq!);
            if (current && current.rev === entry.rev) await tx.store.delete(entry.seq!);
            else if (current) await tx.store.put({ ...current, attempts: 0 });
            await tx.done;
            r.bus.emit(['outbox']);
          }
          attempt = 0;
          break;
        }
        case 'pause':
          status.update((s) => ({ ...s, phase: 'signed-out' }));
          return 'paused';
        case 'drop': {
          await r.db.delete('outbox', entry.seq!);
          r.bus.emit(['outbox']);
          if (verdict.message) deps.notice(verdict.message);
          await settleRefetches(touchesOf(entry.op));
          break;
        }
        case 'retry': {
          await r.db.put('outbox', { ...entry, attempts: entry.attempts + 1 });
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
      cursor = page.cursor;
      if (last) {
        if (boot) await sweepMissing(r, boot);
        await r.db.put('meta', cursor, CURSOR);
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
            console.error('sync cycle failed', e);
            status.update((s) => ({ ...s, phase: 'retrying' }));
            scheduleRetry(undefined);
          }
        } while (again);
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
      clearTimeout(timer);
      clearTimeout(kickTimer);
      unsubscribeBus();
    },
  };
}
