import { createApi, isNotFound, settle, USER, withTimeout, type Api, type Patience, type Result } from '../src/api/client.ts';
import type { User } from '../src/api/types.ts';
import { uuidv7 } from '../src/lib/uuid.ts';

/** The Doppio this browser saves to, and the token that says whose library it is. */
export interface Connection {
  server: string;
  token: string;
  username: string;
  /** Connections made before 1.3 have only a name. */
  userId?: string;
}

const KEY = 'connection';

/** An open page belongs to one library, even when its token is replaced. */
export const libraryOf = ({ server, username }: Connection) => `${username} ${server}`;

export async function connection(): Promise<Connection | null> {
  return ((await chrome.storage.local.get(KEY))[KEY] as Connection | undefined) ?? null;
}

/**
 * The token is all that says who this is. A cookie from the web app may belong to someone else.
 * With `keepalive` a request goes through although the popup closes, but Chrome limits how much it
 * holds. The worker does not need it.
 */
export function apiOf({ server, token }: Pick<Connection, 'server' | 'token'>, { patience, keepalive }: { patience?: Patience; keepalive?: boolean } = {}): Api {
  const send: typeof fetch = (input, init) => {
    const request = new Request(input, init);
    request.headers.set('authorization', `Bearer ${token}`);
    return fetch(request, { credentials: 'omit', keepalive });
  };
  return createApi(withTimeout(send, patience), server);
}

/** What a person types as the address of their Doppio, as an origin. */
export function serverFrom(typed: string): string | null {
  const text = typed.trim();
  try {
    const url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`);
    // Pasting an email address must not turn its domain into the destination for a token.
    if (url.username || url.password) return null;
    // Chrome takes a host with spaces in it and only escapes them.
    return /^https?:$/.test(url.protocol) && /^[a-z0-9.:[\]_-]+$/.test(url.hostname) ? url.origin : null;
  } catch {
    return null;
  }
}

/** Others on the way can read what goes over plain http, unless it stays on this computer. */
export const isOpen = (server: string) => server.startsWith('http://') && !/^http:\/\/(localhost|127\.0\.0\.1|\[::1\])(:|$)/.test(server);

/** Chrome asks the person. It only does so right after a click, so nothing may come before this. */
export const mayReach = (server: string) => chrome.permissions.request({ origins: [`${server}/*`] });

/** Chrome keeps a permission that an administrator made permanent. */
const forget = (server: string) => chrome.permissions.remove({ origins: [`${server}/*`] }).catch(() => false);

/** Whose token this is. Fails with a 403 when it is read-only. */
export async function check(to: Pick<Connection, 'server' | 'token'>): Promise<Result<User>> {
  const who = await settle<User>(apiOf(to).GET('/api/v1/me'), USER);
  if (!who.ok) return who;
  if (who.data.token_read_only === true) {
    return { ok: false, failure: { status: 403, code: 'forbidden', message: 'This token can only read.' } };
  }
  if (who.data.token_read_only === false) return who;
  // Older servers only report read-only access on a write. A fresh ID names no existing token.
  const write = await settle<undefined>(apiOf(to).DELETE('/api/v1/tokens/{id}', { params: { path: { id: uuidv7() } } }), 'nothing');
  return write.ok || isNotFound(write.failure) ? who : write;
}

/** Leaves permission for one Doppio at most: the new one, or the one before if this fails. */
export async function connect(server: string, token: string): Promise<Result<User>> {
  const before = await connection();
  const who = await check({ server, token });
  if (who.ok) await chrome.storage.local.set({ [KEY]: { server, token, username: who.data.username, userId: who.data.id } satisfies Connection });
  const unused = who.ok ? before?.server : server;
  if (unused && unused !== (who.ok ? server : before?.server)) await forget(unused);
  return who;
}

export async function disconnect({ server }: Connection): Promise<void> {
  await chrome.storage.local.remove(KEY);
  await forget(server);
}

/** Chrome does not update an extension that was loaded from a folder. Whether this Doppio has a newer one. */
export async function hasNewer({ server }: Connection): Promise<boolean> {
  try {
    const { version } = await (await fetch(`${server}/doppio-extension.json`, { credentials: 'omit', cache: 'no-cache', redirect: 'error' })).json();
    return version.localeCompare(chrome.runtime.getManifest().version, 'en', { numeric: true }) > 0;
  } catch {
    // An older Doppio does not say.
    return false;
  }
}
