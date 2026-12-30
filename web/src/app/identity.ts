import { createApi, settle, USER as PERSON, withTimeout, type Result } from '../api/client.ts';
import type { User } from '../api/types.ts';
import { forgetAllSharedFiles } from './share.ts';

/**
 * Who this browser is signed in as. The session is one cookie that every tab shares and no script
 * can read, so a tab has to be told when it starts to belong to someone else.
 *
 * Requests made for a person hold a shared lock, and signing in or out holds it exclusively. The
 * cookie therefore cannot change between the check and the request. CHANGING is set while the
 * cookie may be anyone's. If a tab dies halfway, the mark stays and the next tab asks the server.
 *
 * SIGNING_OUT holds the id of someone who signed out here before the server heard of it. Until it
 * has, the cookie still works, so nobody asks who it belongs to and no library opens from it.
 */
const USER = 'doppio.user';
const CHANGING = 'doppio.session-changing';
const SIGNING_OUT = 'doppio.signing-out';
const LOCK = 'doppio-session';

export const patientFetch = withTimeout((...a) => fetch(...a));
export const publicApi = createApi(patientFetch, location.origin);

export function cachedUser(): User | null {
  try {
    return JSON.parse(localStorage.getItem(USER) ?? 'null');
  } catch {
    return null;
  }
}

async function remember(user: User): Promise<void> {
  const previous = cachedUser();
  localStorage.setItem(USER, JSON.stringify(user));
  if (previous && previous.id !== user.id) await forgetAllSharedFiles();
}

/** Without locks (plain HTTP away from localhost) the checks before and after a request remain. */
async function locked<T>(mode: LockMode, fn: () => Promise<T>): Promise<T> {
  return navigator.locks ? await navigator.locks.request(LOCK, { mode }, fn) : fn();
}

/** Keep a new sign-in from reopening a library during local cleanup. */
export function changingSession<T>(fn: () => Promise<T>): Promise<T> {
  return locked('exclusive', fn);
}

/** Who signed out here without the server knowing yet. */
export const signingOut = (): string | null => localStorage.getItem(SIGNING_OUT);

const signedOut: Result<User> = { ok: false, failure: { status: 401, code: 'unauthorized', message: 'You signed out.' } };

async function ask(): Promise<Result<User>> {
  if (signingOut()) return signedOut;
  const me = await settle<User>(publicApi.GET('/api/v1/me'), PERSON);
  if (signingOut()) return signedOut;
  if (me.ok) await remember(me.data);
  if (me.ok || me.failure.status === 401) localStorage.removeItem(CHANGING);
  return me;
}

export const askWhoIsSignedIn = (): Promise<Result<User>> => locked('shared', ask);

/** Run a request that sets the session cookie. Someone signing in replaces a sign out that waited. */
export function signInWith(request: () => Promise<Result<User>>): Promise<Result<User>> {
  return changingSession(async () => {
    if (signingOut()) await endSession();
    localStorage.setItem(CHANGING, '1');
    const res = await request();
    if (res.ok) {
      localStorage.removeItem(SIGNING_OUT);
      await remember(res.data);
    }
    if (res.ok || res.failure.status !== 'network') localStorage.removeItem(CHANGING);
    return res;
  });
}

/**
 * Forget this person here and now, whatever the server says about it later. Their entry goes first,
 * which makes room for the mark when storage is full.
 */
export async function startSignOut(userId: string): Promise<void> {
  localStorage.removeItem(USER);
  localStorage.setItem(SIGNING_OUT, userId);
  await forgetAllSharedFiles();
}

async function endSession(): Promise<boolean> {
  const res = await settle<undefined>(publicApi.DELETE('/api/v1/session'), 'nothing');
  if (res.ok) {
    localStorage.removeItem(SIGNING_OUT);
    localStorage.removeItem(CHANGING);
  }
  return res.ok;
}

/** Tell the server about a sign out that it has not heard of. Returns whether it knows now. */
export const finishSignOut = (): Promise<boolean> => changingSession(async () => !signingOut() || endSession());

/** A fetch that only works while `userId` is the person signed in. Otherwise nothing is sent. */
export function fetchAs(userId: string, onOtherPerson: () => void): typeof fetch {
  const check = () => {
    if (cachedUser()?.id === userId) return;
    onOtherPerson();
    throw new Error('someone else is signed in');
  };
  return (input, init) =>
    locked('shared', async () => {
      if (localStorage.getItem(CHANGING) !== null) {
        const me = await ask();
        if (!me.ok && me.failure.status !== 401) throw new Error('cannot tell who is signed in');
      }
      check();
      const res = await fetch(input, init);
      check();
      return res;
    });
}

/** Another tab signed someone in or out. */
export function onUserChange(fn: () => void): void {
  window.addEventListener('storage', (e) => {
    if (e.key === USER || e.key === null) fn();
  });
}
