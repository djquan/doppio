import { createApi, settle, USER as A_USER, withTimeout, type Result } from '../api/client.ts';
import type { User } from '../api/types.ts';

/**
 * Who this browser is signed in as. The session is one cookie that every tab shares and no script
 * can read, so a tab has to be told when it starts to belong to someone else.
 *
 * Requests made for a person hold a shared lock, and signing in or out holds it exclusively. The
 * cookie therefore cannot change between the check and the request. CHANGING is set while the
 * cookie may be anyone's. If a tab dies halfway, the mark stays and the next tab asks the server.
 */
const USER = 'doppio.user';
const CHANGING = 'doppio.session-changing';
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

function remember(user: User | null): void {
  if (user) localStorage.setItem(USER, JSON.stringify(user));
  else localStorage.removeItem(USER);
}

/** Without locks (plain HTTP away from localhost) the checks before and after a request remain. */
async function locked<T>(mode: LockMode, fn: () => Promise<T>): Promise<T> {
  return navigator.locks ? await navigator.locks.request(LOCK, { mode }, fn) : fn();
}

async function ask(): Promise<Result<User>> {
  const me = await settle<User>(publicApi.GET('/api/v1/me'), A_USER);
  if (me.ok) remember(me.data);
  if (me.ok || me.failure.status === 401) localStorage.removeItem(CHANGING);
  return me;
}

export const askWhoIsSignedIn = (): Promise<Result<User>> => locked('shared', ask);

/** Run a request that sets the session cookie. */
export function signInWith(request: () => Promise<Result<User>>): Promise<Result<User>> {
  return locked('exclusive', async () => {
    localStorage.setItem(CHANGING, '1');
    const res = await request();
    if (res.ok) remember(res.data);
    if (res.ok || res.failure.status !== 'network') localStorage.removeItem(CHANGING);
    return res;
  });
}

export function signOut(): Promise<Result<undefined>> {
  return locked('exclusive', async () => {
    localStorage.setItem(CHANGING, '1');
    const res = await settle<undefined>(publicApi.DELETE('/api/v1/session'), 'nothing');
    remember(null);
    if (res.ok || res.failure.status !== 'network') localStorage.removeItem(CHANGING);
    return res;
  });
}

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
