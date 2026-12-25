import { randomUUID } from 'node:crypto';
import { book, paper, scan } from '../../web/e2e/support/files.ts';
import { BOOKS, reported } from '../../web/e2e/support/books.ts';
import { MAILBOX, type Doppio } from '../../web/e2e/support/restartable.ts';
import type { Site } from './site.ts';

export const PASSWORD = 'correct horse battery staple';

type Ask = (method: string, path: string, body?: object | Buffer) => Promise<unknown>;

/** Requests of a person, who is signed in by the first one. */
function asking(server: Doppio): Ask {
  const origin = server.url;
  let cookie = '';
  return async (method, path, body) => {
    const file = Buffer.isBuffer(body);
    const res = await fetch(`${origin}/api/v1${path}`, {
      method,
      headers: { 'content-type': file ? 'application/octet-stream' : 'application/json', origin, cookie },
      body: file ? new Uint8Array(body) : body && JSON.stringify(body),
    });
    if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${await res.text()}`);
    cookie ||= res.headers.get('set-cookie')?.split(';')[0] ?? '';
    return res.status === 204 ? null : res.json();
  };
}

async function asDan(server: Doppio): Promise<Ask> {
  const ask = asking(server);
  await ask('POST', '/session', { username: 'dan', password: PASSWORD });
  return ask;
}

/** Put a PDF, a scan and a book with a note at its end in the library of dan. */
export async function giveFiles(server: Doppio): Promise<void> {
  const ask = await asDan(server);
  for (const { name, buffer } of [paper(), scan(), book()]) await ask('PUT', `/documents/${uuid()}/file?name=${name}&at=${Date.now()}`, buffer);
}

/** What dan highlighted in two books on a Kindle. */
export async function giveBooks(server: Doppio, site: Site): Promise<void> {
  const ask = await asDan(server);
  for (const [i, book] of BOOKS.entries()) await ask('PUT', `/kindle/books/${book.asin}`, reported(book, `${site.url}/drawn/640x960-${i * 160 + 30}.png`));
}

const LETTER = ['From: Kettle <news@kettle.example>', `To: ${MAILBOX.username}`, 'Subject: Water first', 'Message-ID: <1@kettle.example>', 'Content-Type: text/html; charset=utf-8', '', '<p>Most of a cup is water.</p>'].join('\r\n');

/** Connect dan to a mailbox with one newsletter in it, and wait until that is an article. */
export async function giveNewsletter(server: Doppio): Promise<void> {
  const port = await server.runWithMail([LETTER]);
  const ask = await asDan(server);
  await ask('PUT', '/mailbox', { ...MAILBOX, host: 'localhost', port });
  for (let i = 0; i < 100; i++) {
    const feeds = (await ask('GET', '/subscriptions')) as { kind: string }[];
    if (feeds.some((s) => s.kind === 'newsletter')) return;
    await new Promise((ok) => setTimeout(ok, 100));
  }
  throw new Error('the newsletter did not arrive');
}

/** An account called dan with the whole site in its library, as if someone had read for a while. */
export async function seed(server: Doppio, site: Site): Promise<void> {
  const ask = asking(server);
  await ask('POST', '/setup', { setup_token: server.setupToken, username: 'dan', password: PASSWORD });
  for (const feed of site.feeds) await ask('PUT', `/subscriptions/${uuid()}`, { feed_url: feed.url, folder: feed.folder });
  const inks = ['yellow', 'green', 'blue', 'pink'];
  let made = 0;
  // The clock of the device may be a second behind, and what a test saves has to come out newer.
  const at = Date.now() - 60_000;
  for (const page of site.saved) {
    const id = uuid();
    await ask('PUT', `/documents/${id}`, { url: page.url, title: page.title, location: page.location, tags: page.tags, at });
    for (const quote of page.quotes) {
      const extra = made % 2 ? {} : { note: 'Worth coming back to.', tags: ['ideas'] };
      await ask('PUT', `/highlights/${uuid()}`, { document_id: id, quote, color: inks[made++ % 4], at, ...extra });
    }
  }
}

/** Doppio wants ids that sort by time. */
function uuid(): string {
  const time = Date.now().toString(16).padStart(12, '0');
  return `${time.slice(0, 8)}-${time.slice(8)}-7${randomUUID().slice(15)}`;
}
