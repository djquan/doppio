import { createApi, settle, type ApiFailure } from '../api/client.ts';
import type { User } from '../api/types.ts';
import { deleteReplica } from '../replica/db.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { syncContent, DEFAULT_BUDGET, IMAGE_CACHE } from '../sync/content.ts';
import { createEngine, type Engine, type SyncStatus } from '../sync/engine.ts';
import { createMutations, type Mutations } from '../sync/mutations.ts';
import { go, route } from './router.ts';
import { toast } from './toasts.ts';

export type Phase = 'boot' | 'unreachable' | 'setup' | 'login' | 'ready';

const USER_KEY = 'doppio.user';
const BUDGET_KEY = 'doppio.offlineBudget';

export function offlineBudget(): number {
  const n = Number(localStorage.getItem(BUDGET_KEY));
  return Number.isFinite(n) && n > 0 ? n : DEFAULT_BUDGET;
}
export function setOfflineBudget(n: number): void {
  localStorage.setItem(BUDGET_KEY, String(n));
}

class App {
  phase = $state<Phase>('boot');
  user = $state.raw<User | null>(null);
  replica = $state.raw<Replica | null>(null);
  engine = $state.raw<Engine | null>(null);
  mutations = $state.raw<Mutations | null>(null);
  failure = $state.raw<ApiFailure | null>(null);
  status = $state.raw<SyncStatus>({ phase: 'idle', pending: 0, lastSyncedAt: null, ready: false });
  /** Set when the session ended while changes were waiting. */
  signedOut = $state(false);
}

export const app = new App();

const api = createApi((...a) => fetch(...a), location.origin);

function cachedUser(): User | null {
  try {
    return JSON.parse(localStorage.getItem(USER_KEY) ?? 'null');
  } catch {
    return null;
  }
}

let stopTriggers: (() => void) | null = null;
let unsubscribeStatus: (() => void) | null = null;

async function activate(user: User): Promise<void> {
  if (app.user?.id === user.id && app.phase === 'ready') return;
  await deactivate();
  localStorage.setItem(USER_KEY, JSON.stringify(user));
  const replica = await openUserReplica(user.id);
  const engine = createEngine({
    replica,
    fetch: (...a) => fetch(...a),
    base: location.origin,
    notice: (m) => toast(m),
    afterSync: async (a, r) => {
      const prefetch = () =>
        syncContent(r, a, {
          budget: offlineBudget(),
          fetchImage: (u) => fetch(u, { credentials: 'same-origin' }),
          caches: typeof caches === 'undefined' ? undefined : caches,
          online: () => navigator.onLine,
        });
      const locks = navigator.locks;
      if (!locks) void prefetch();
      else void locks.request(`doppio-prefetch-${r.userId}`, { ifAvailable: true }, (l) => (l ? prefetch() : undefined));
    },
  });
  app.user = user;
  app.replica = replica;
  app.engine = engine;
  app.mutations = createMutations(replica, () => engine.kick());
  app.signedOut = false;
  unsubscribeStatus = engine.status.subscribe((s) => {
    app.status = s;
    app.signedOut = s.phase === 'signed-out';
  });
  stopTriggers = installTriggers(engine);
  app.phase = 'ready';
  void engine.cycle({ force: true });
  void navigator.storage?.persist?.();
}

async function deactivate(): Promise<void> {
  stopTriggers?.();
  unsubscribeStatus?.();
  stopTriggers = unsubscribeStatus = null;
  app.engine?.stop();
  if (app.replica) closeReplica(app.replica);
  app.engine = app.replica = app.mutations = null;
  app.user = null;
}

function installTriggers(engine: Engine): () => void {
  const now = () => void engine.cycle({ force: true });
  const onVisible = () => document.visibilityState === 'visible' && now();
  addEventListener('focus', now);
  addEventListener('online', now);
  document.addEventListener('visibilitychange', onVisible);
  const interval = setInterval(() => {
    if (document.visibilityState === 'visible') void engine.cycle();
  }, 60_000);
  return () => {
    removeEventListener('focus', now);
    removeEventListener('online', now);
    document.removeEventListener('visibilitychange', onVisible);
    clearInterval(interval);
  };
}

export async function boot(): Promise<void> {
  const status = await settle<{ setup_required: boolean }>(api.GET('/api/v1/status'));
  if (status.ok && status.data.setup_required) {
    app.phase = 'setup';
    go('#/setup', { replace: true });
    return;
  }
  const me = await settle<User>(api.GET('/api/v1/me'));
  if (me.ok) return activate(me.data);
  if (me.failure.status === 401) {
    app.phase = 'login';
    const r = route.get();
    if (r.name !== 'join' && r.name !== 'login') go('#/login', { replace: true });
    return;
  }
  const user = cachedUser();
  if (user) return activate(user);
  app.failure = me.failure;
  app.phase = 'unreachable';
}

export async function login(username: string, password: string): Promise<ApiFailure | null> {
  const res = await settle<User>(api.POST('/api/v1/session', { body: { username, password } }));
  if (!res.ok) return res.failure;
  await finishAuth(res.data);
  return null;
}

export async function finishAuth(user: User): Promise<void> {
  const resuming = app.phase === 'ready' && app.user?.id === user.id;
  if (resuming) {
    app.signedOut = false;
    void app.engine?.cycle({ force: true });
  } else {
    await activate(user);
  }
  const r = route.get();
  if (r.name === 'login' || r.name === 'setup' || r.name === 'join') go('#/inbox', { replace: true });
}

export async function setup(token: string, username: string, password: string): Promise<ApiFailure | null> {
  const res = await settle<User>(api.POST('/api/v1/setup', { body: { setup_token: token, username, password } }));
  if (!res.ok) return res.failure;
  const login = await settle<User>(api.POST('/api/v1/session', { body: { username, password } }));
  if (!login.ok) return login.failure;
  await finishAuth(login.data);
  return null;
}

export async function join(code: string, username: string, password: string): Promise<ApiFailure | null> {
  const res = await settle<User>(api.POST('/api/v1/invites/accept', { body: { code, username, password } }));
  if (!res.ok) return res.failure;
  const session = await settle<User>(api.POST('/api/v1/session', { body: { username, password } }));
  if (!session.ok) return session.failure;
  await finishAuth(session.data);
  return null;
}

export async function pendingCount(): Promise<number> {
  return app.replica ? app.replica.db.count('outbox') : 0;
}

/** Delete this person's local copy and end the session. */
export async function logout(): Promise<{ serverReached: boolean }> {
  const user = app.user;
  const res = await settle<undefined>(api.DELETE('/api/v1/session'));
  await deactivate();
  if (user) await deleteReplica(user.id);
  localStorage.removeItem(USER_KEY);
  try {
    await caches.delete(IMAGE_CACHE);
  } catch {
    /* no cache storage */
  }
  app.phase = 'login';
  go('#/login');
  return { serverReached: res.ok || res.failure.status !== 'network' };
}
