import { settle, STATUS, USER, type ApiFailure } from '../api/client.ts';
import type { User } from '../api/types.ts';
import { deleteReplica, unsentIn, type Trouble } from '../replica/db.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { syncContent, sweepImages, DEFAULT_BUDGET, IMAGE_CACHE } from '../sync/content.ts';
import { createEngine, type Engine, type SyncStatus } from '../sync/engine.ts';
import { createMutations, type Mutations } from '../sync/mutations.ts';
import { resetDialogs } from './dialogs.ts';
import { draftsOf, dropDrafts } from './drafts.ts';
import { dropFolders, loadFolders } from './folders.ts';
import {
  askWhoIsSignedIn,
  cachedUser,
  fetchAs,
  finishSignOut,
  onUserChange,
  patientFetch,
  publicApi,
  signingOut,
  signInWith,
  startSignOut,
} from './identity.ts';
import { go, route } from './router.ts';
import { offerNote, toast, toasts } from './toasts.ts';
import { forgetUndo } from './undo.ts';

export type Phase = 'boot' | 'unreachable' | 'setup' | 'login' | 'ready';

const BUDGET_KEY = 'doppio.offlineBudget';

export function offlineBudget(): number {
  const n = Number(localStorage.getItem(BUDGET_KEY));
  return Number.isInteger(n) && n > 0 && n <= 500 ? n : DEFAULT_BUDGET;
}
export function setOfflineBudget(n: number): void {
  localStorage.setItem(BUDGET_KEY, String(n));
  app.engine?.kick();
}

class App {
  phase = $state<Phase>('boot');
  user = $state.raw<User | null>(null);
  replica = $state.raw<Replica | null>(null);
  engine = $state.raw<Engine | null>(null);
  mutations = $state.raw<Mutations | null>(null);
  failure = $state.raw<ApiFailure | null>(null);
  status = $state.raw<SyncStatus>({ phase: 'idle', pending: 0, lastSyncedAt: null, ready: false });
  /** Set while the copy on this device cannot be used. */
  trouble = $state<Trouble | null>(null);
  /** Set when the session ended while changes were waiting. */
  signedOut = $state(false);
}

export const app = new App();

let stopTriggers: (() => void) | null = null;
let unsubscribeStatus: (() => void) | null = null;

async function activate(user: User): Promise<void> {
  if (app.user?.id === user.id && app.phase === 'ready') return;
  await deactivate();
  app.user = user;
  loadFolders(user.id);
  let replica: Replica;
  try {
    replica = await openUserReplica(user.id, (t) => {
      app.trouble = t;
      app.engine?.stop();
    });
  } catch (e) {
    console.error('the local copy did not open', e);
    app.phase = 'boot';
    return;
  }
  app.trouble = null;
  const storage = typeof caches === 'undefined' ? undefined : caches;
  const refused = new Set<string>();
  const engine = createEngine({
    replica,
    fetch: fetchAs(user.id, () => void followUser()),
    base: location.origin,
    notice: (message, note) => (note ? offerNote(message, note) : toast(message)),
    afterSync: async (a, r) => {
      const prefetch = () =>
        syncContent(r, a, {
          budget: offlineBudget(),
          fetchImage: patientFetch,
          caches: storage,
          refused,
          online: () => navigator.onLine && r.open,
        }).catch((e) => {
          if (r.open) console.error('prefetch failed', e);
        });
      const locks = navigator.locks;
      if (!locks) void prefetch();
      else void locks.request(`doppio-prefetch-${r.userId}`, { ifAvailable: true }, (l) => (l ? prefetch() : undefined));
    },
  });
  app.replica = replica;
  app.engine = engine;
  app.mutations = createMutations(replica, () => engine.kick());
  app.signedOut = false;
  let syncedAt: number | null = null;
  unsubscribeStatus = engine.status.subscribe((s) => {
    app.status = s;
    if (s.phase === 'signed-out' && !app.signedOut) void offerSetup();
    // A new attempt proves nothing until it has read something, and the form would lose what was
    // typed. Without a connection nobody can sign in, and the library is here to read.
    if (s.phase === 'signed-out') app.signedOut = true;
    else if (s.phase === 'offline' || s.lastSyncedAt !== syncedAt) app.signedOut = false;
    syncedAt = s.lastSyncedAt;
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
  if (app.user) resetDialogs();
  app.user = app.trouble = null;
  toasts.set([]);
  forgetUndo();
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

let switching: Promise<void> = Promise.resolve();

/** Open this person's library, or the sign in screen. One change finishes before the next starts. */
function show(user: User | null): Promise<void> {
  switching = switching
    .catch(() => {})
    .then(async () => {
      if (user) return activate(user);
      await deactivate();
      app.phase = 'login';
      const r = route.get();
      if (r.name !== 'join' && r.name !== 'login') go('#/login', { replace: true });
    });
  return switching;
}

let following: Promise<void> | null = null;

/** Another tab changed who is signed in, so this one stops and follows. */
function followUser(): Promise<void> {
  following ??= (async () => {
    const before = app.user;
    for (let user = cachedUser(); user?.id !== app.user?.id; user = cachedUser()) {
      app.engine?.stop();
      await show(user);
    }
    if (!app.user || app.user.id === before?.id) return;
    go('#/inbox', { replace: true });
    if (before) toast(`This browser is now signed in as ${app.user.username}.`);
  })().finally(() => (following = null));
  return following;
}

/** The server may have been set up afresh since this browser last saw it. */
async function offerSetup(): Promise<boolean> {
  const status = await settle<{ setup_required: boolean }>(publicApi.GET('/api/v1/status'), STATUS);
  if (!status.ok || !status.data.setup_required) return false;
  await deactivate();
  app.phase = 'setup';
  go('#/setup', { replace: true });
  return true;
}

/** Someone who was here before gets their library at once. The engine finds out if the session ended. */
export async function boot(): Promise<void> {
  onUserChange(() => void followUser());
  retrySignOut();
  const leaving = signingOut();
  if (leaving) {
    await removeLibrary(leaving);
    void finishSignOut().then((told) => told && offerSetup());
    return show(null);
  }
  const user = cachedUser();
  if (user && route.get().name !== 'join') return show(user);
  const [fresh, me] = await Promise.all([offerSetup(), askWhoIsSignedIn()]);
  if (fresh) return;
  if (me.ok) return show(me.data);
  if (me.failure.status === 401) return show(null);
  if (user) return show(user);
  app.failure = me.failure;
  app.phase = 'unreachable';
}

const signIn = async (request: Parameters<typeof signInWith>[0]): Promise<ApiFailure | null> => {
  const res = await signInWith(request);
  if (!res.ok) return res.failure;
  await finishAuth(res.data);
  return null;
};

async function finishAuth(user: User): Promise<void> {
  if (app.phase === 'ready' && app.user?.id === user.id) {
    app.signedOut = false;
    void app.engine?.cycle({ force: true });
  } else {
    await show(user);
  }
  const r = route.get();
  if (r.name === 'login' || r.name === 'setup' || r.name === 'join') go('#/inbox', { replace: true });
}

export const login = (username: string, password: string) =>
  signIn(() => settle(publicApi.POST('/api/v1/session', { body: { username, password } }), USER));

export const setup = (token: string, username: string, password: string) =>
  signIn(() => settle(publicApi.POST('/api/v1/setup', { body: { setup_token: token, username, password } }), USER));

export const join = (code: string, username: string, password: string) =>
  signIn(() => settle(publicApi.POST('/api/v1/invites/accept', { body: { code, username, password } }), USER));

/** How many changes would be lost by signing out now. */
export async function pendingCount(): Promise<number> {
  if (!app.user || !app.replica) return 0;
  return (await app.replica.db.count('outbox')) + draftsOf(app.user.id).length;
}

/** Changes that wait in a local copy this version cannot open. */
export async function unsentHere(): Promise<number> {
  const user = cachedUser();
  return user ? (await unsentIn(user.id)) : 0;
}

/** Give up a local copy that a newer version made. What is being typed is kept apart and stays. */
export async function startOver(): Promise<void> {
  const user = cachedUser();
  if (user) await deleteReplica(user.id);
  location.reload();
}

/** Delete someone's local copy and the images nobody else in this browser needs. */
async function removeLibrary(userId: string): Promise<void> {
  await deleteReplica(userId);
  if (typeof caches === 'undefined') return;
  await sweepImages(caches).catch(() => caches.delete(IMAGE_CACHE));
}

/** While the server has not heard of a sign out, tell it as soon as it answers again. */
function retrySignOut(): void {
  const retry = () => void (signingOut() && document.visibilityState === 'visible' && finishSignOut());
  addEventListener('focus', retry);
  addEventListener('online', retry);
  document.addEventListener('visibilitychange', retry);
  setInterval(retry, 30_000);
}

/** Delete this person's local copy and end the session, now here and as soon as possible on the server. */
export async function logout(): Promise<{ serverReached: boolean }> {
  const user = app.user;
  app.engine?.stop();
  if (user) {
    // Drafts go first. A window that is still open keeps what is being typed in it for the next sign in.
    dropDrafts(user.id);
    dropFolders(user.id);
    await startSignOut(user.id);
  }
  await show(null);
  if (user) await removeLibrary(user.id);
  return { serverReached: await finishSignOut() };
}
