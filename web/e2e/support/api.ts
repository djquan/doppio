/** Talks to a running doppio over plain HTTP, the way an extension or script would. */

export interface Account {
  username: string;
  password: string;
  token: string;
  id: string;
}

export const PASSWORD = 'correct horse battery staple';

async function call(url: string, init: RequestInit & { token?: string; json?: unknown }) {
  const headers: Record<string, string> = {};
  if (init.token) headers.authorization = `Bearer ${init.token}`;
  if (init.json !== undefined) headers['content-type'] = 'application/json';
  const res = await fetch(url, { ...init, headers: { ...headers, ...(init.headers as Record<string, string>) }, body: init.json !== undefined ? JSON.stringify(init.json) : init.body });
  const text = await res.text();
  let body: any;
  try {
    body = text ? JSON.parse(text) : undefined;
  } catch {
    body = text;
  }
  if (!res.ok) throw new Error(`${init.method ?? 'GET'} ${url} answered ${res.status}: ${text}`);
  return { body, res };
}

export async function setupAdmin(base: string, setupToken: string, username = 'dan'): Promise<Account> {
  await call(`${base}/api/v1/setup`, { method: 'POST', json: { setup_token: setupToken, username, password: PASSWORD } });
  return signIn(base, username);
}

export async function signIn(base: string, username: string, password = PASSWORD): Promise<Account> {
  const { body: user, res } = await call(`${base}/api/v1/session`, { method: 'POST', json: { username, password } });
  const cookie = res.headers.get('set-cookie')!.split(';')[0]!;
  const { body } = await call(`${base}/api/v1/tokens`, { method: 'POST', json: { name: 'e2e' }, headers: { cookie, 'sec-fetch-site': 'same-origin' } });
  return { username, password, token: body.secret, id: user.id };
}

export async function invite(base: string, admin: Account, username: string): Promise<Account> {
  const { body } = await call(`${base}/api/v1/invites`, { method: 'POST', token: admin.token });
  await call(`${base}/api/v1/invites/accept`, { method: 'POST', json: { code: body.code, username, password: PASSWORD } });
  return signIn(base, username);
}

export const authed = (base: string, who: Account) => ({
  get: async (path: string) => (await call(`${base}/api/v1${path}`, { token: who.token })).body,
  put: async (path: string, json: unknown) => (await call(`${base}/api/v1${path}`, { method: 'PUT', token: who.token, json })).body,
  post: async (path: string, json?: unknown) => (await call(`${base}/api/v1${path}`, { method: 'POST', token: who.token, json })).body,
  patch: async (path: string, json: unknown) => (await call(`${base}/api/v1${path}`, { method: 'PATCH', token: who.token, json })).body,
  del: async (path: string) => (await call(`${base}/api/v1${path}`, { method: 'DELETE', token: who.token })).body,
});
