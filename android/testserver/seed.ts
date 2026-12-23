import { randomUUID } from 'node:crypto';
import type { Doppio } from './doppio.ts';
import type { Site } from './site.ts';

export const PASSWORD = 'correct horse battery staple';

/** An account called dan with the whole site in its library, as if someone had read for a while. */
export async function seed(server: Doppio, site: Site): Promise<void> {
  const origin = server.url;
  let cookie = '';
  const ask = async (method: string, path: string, body?: object) => {
    const res = await fetch(`${origin}/api/v1${path}`, {
      method,
      headers: { 'content-type': 'application/json', origin, cookie },
      body: body && JSON.stringify(body),
    });
    if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${await res.text()}`);
    cookie ||= res.headers.get('set-cookie')?.split(';')[0] ?? '';
    return res.status === 204 ? null : res.json();
  };
  await ask('POST', '/setup', { setup_token: server.setupToken, username: 'dan', password: PASSWORD });
  for (const feed of site.feeds) await ask('PUT', `/subscriptions/${uuid()}`, { feed_url: feed.url, folder: feed.folder });
  const inks = ['yellow', 'green', 'blue', 'pink'];
  let made = 0;
  for (const page of site.saved) {
    const id = uuid();
    await ask('PUT', `/documents/${id}`, { url: page.url, title: page.title, location: page.location, tags: page.tags, at: Date.now() });
    for (const quote of page.quotes) {
      const extra = made % 2 ? {} : { note: 'Worth coming back to.', tags: ['ideas'] };
      await ask('PUT', `/highlights/${uuid()}`, { document_id: id, quote, color: inks[made++ % 4], at: Date.now(), ...extra });
    }
  }
}

/** Doppio wants ids that sort by time. */
function uuid(): string {
  const time = Date.now().toString(16).padStart(12, '0');
  return `${time.slice(0, 8)}-${time.slice(8)}-7${randomUUID().slice(15)}`;
}
