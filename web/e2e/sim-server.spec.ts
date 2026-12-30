import { expect, test } from '@playwright/test';
import type { Change } from '../src/api/types.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { mulberry32 } from '../src/sync/testing/harness.ts';
import { SimServer } from '../src/sync/testing/sim-server.ts';
import { serve } from '../src/testing/http-server.ts';
import { setupAdmin } from './support/api.ts';
import { startDoppio } from './support/server.ts';

/**
 * The simulator repeats the server's rules by hand, and the tests of the sync engine believe it.
 * Here the same requests go to it and to the real server: a few for what seldom happens by chance,
 * then a long random walk. After each one both must give the same answer, and tell a device the same
 * changes in the same order.
 */

type Send = (method: string, path: string, body?: unknown) => Promise<Response>;

/** What only a page or a feed can say. The simulator reads neither. */
const FROM_THE_WEB = ['content_id', 'content_state', 'excerpt', 'word_count', 'author', 'site_name', 'image_url', 'published_at', 'site_url', 'created_at'];

/** An error is only its code, because the message is for people. */
const comparable = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value), (key, v) => (FROM_THE_WEB.includes(key) || key === 'message' ? undefined : v));

async function answered(res: Response) {
  const text = await res.text();
  return { status: res.status, body: comparable(text ? JSON.parse(text) : null) };
}

/** Everything that a device at `from` hears, in pages of two. An empty one says when it began. */
async function pull(send: Send, from: number, empty = false) {
  const changes: Change[] = [];
  let cursor = from;
  let began = '';
  for (let pages = 1; ; pages++) {
    const page = (await (await send('GET', `/sync?cursor=${cursor}&limit=2${began}`)).json()) as { changes: Change[]; has_more: boolean; cursor: number; rev: number };
    if (empty) began ||= `&bootstrap_rev=${page.rev}`;
    changes.push(...page.changes);
    cursor = page.cursor;
    if (!page.has_more) return { changes, pages, cursor };
  }
}

/** The server deletes what belongs to a row in no particular order, so neighbors of a kind go by id. */
function inOrder(changes: Change[]): Change[] {
  const place = (c: Change) => changes.findLastIndex((other, i) => i <= changes.indexOf(c) && other.type !== c.type);
  return changes.toSorted((a, b) => ('id' in a && 'id' in b && place(a) === place(b) ? a.id.localeCompare(b.id) : changes.indexOf(a) - changes.indexOf(b)));
}

const text = 'A sentence that is long enough to count as an article, with a comma in it. '.repeat(20);

test('the simulator of the sync tests answers as the real server does', async ({}, info) => {
  test.skip(info.project.name !== 'desktop', 'there is no screen in this');
  test.setTimeout(180_000);

  const site = await serve((req, res) => {
    // The server tries a page again much later, so until then no document changes by itself.
    if (req.url !== '/feed') return void res.writeHead(503).end();
    const item = (n: number) => `<item><title>Item ${n}</title><link>${site.url}/item/${n}</link><guid>${n}</guid><content:encoded><![CDATA[<p>${text}</p>]]></content:encoded></item>`;
    res.writeHead(200, { 'content-type': 'application/rss+xml' });
    res.end(`<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>${[1, 2, 3, 4, 5].map(item).join('')}</channel></rss>`);
  });
  const doppio = await startDoppio();
  try {
    const { token } = await setupAdmin(doppio.url, doppio.setupToken);
    const headers = { authorization: `Bearer ${token}`, 'content-type': 'application/json' };
    const real: Send = (method, path, body) => fetch(`${doppio.url}/api/v1${path}`, { method, headers, body: JSON.stringify(body) });
    const sim = new SimServer();
    const simulated: Send = (method, path, body) =>
      sim.fetch(`http://sim.test/api/v1${path}`, { method, body: JSON.stringify(body) });
    const cursors = { real: 0, sim: 0 };

    async function expectSameNews(after: string, empty = false) {
      const [a, b] = [await pull(real, cursors.real, empty), await pull(simulated, cursors.sim, empty)];
      [cursors.real, cursors.sim] = [a.cursor, b.cursor];
      const news = (p: typeof a) => comparable({ pages: p.pages, changes: inOrder(p.changes) });
      expect(news(b), `what a device hears after ${after}`).toEqual(news(a));
    }
    async function expectSameAnswer(method: string, path: string, body?: unknown) {
      const sent = Date.now();
      const a = await answered(await real(method, path, body));
      sim.now = Date.now();
      // A future progress clock gets clamped during the HTTP call, before the second request starts.
      if (body && typeof body === 'object' && 'at' in body && typeof body.at === 'number' && body.at > sim.now &&
        a.body && typeof a.body === 'object' && 'progress_at' in a.body && typeof a.body.progress_at === 'number' &&
        a.body.progress_at >= sent && a.body.progress_at <= sim.now) sim.now = a.body.progress_at;
      const b = await answered(await simulated(method, path, body));
      expect(b, `the answer to ${method} ${path} ${JSON.stringify(body)}`).toEqual(a);
      return a.status;
    }
    /** The simulator reads no feeds, so it is given the articles that the server found. */
    async function feedArrives() {
      const { changes, cursor } = await pull(real, cursors.real);
      for (const c of changes) if (c.type === 'document') sim.documents.set(c.document.id, { value: c.document, rev: ++sim.rev, clocks: {} });
      [cursors.real, cursors.sim] = [cursor, sim.rev];
    }

    const reached = new Set<string>();
    async function ask(method: string, path: string, body?: unknown) {
      const status = await expectSameAnswer(method, path, body);
      reached.add(`${method} ${path.split('/')[1]} ${status}`);
      if (method === 'PUT' && path.startsWith('/subscriptions/')) await feedArrives();
      else await expectSameNews(`${method} ${path} ${JSON.stringify(body)}`);
    }

    const start = Date.now() - 1000;
    const [feed, saved, copy, note] = [uuidv7(), uuidv7(), uuidv7(), uuidv7()];
    await ask('PUT', `/subscriptions/${feed}`, { feed_url: `${site.url}/feed` });
    const [highlighted, tagged, kept, retagged] = [...sim.documents.keys()];
    await ask('PUT', `/highlights/${uuidv7()}`, { document_id: highlighted, quote: 'q', at: start });
    await ask('PATCH', `/documents/${tagged}`, { tags: ['a'], at: start });
    // Saving a feed item gives it the tags of the save, or else leaves it those that it has.
    await ask('PUT', `/documents/${uuidv7()}`, { url: sim.documents.get(retagged!)!.value.url, tags: ['b'], at: start });
    await ask('PATCH', `/documents/${kept}`, { tags: ['a'], at: start });
    await ask('PUT', `/documents/${uuidv7()}`, { url: sim.documents.get(kept!)!.value.url, at: start + 1 });
    await ask('DELETE', `/subscriptions/${feed}`);
    // A highlight on a deleted article goes to the newer copy of it.
    await ask('PUT', `/documents/${saved}`, { url: `${site.url}/p/1`, at: start });
    await ask('DELETE', `/documents/${saved}`);
    await ask('PUT', `/documents/${copy}`, { url: `${site.url}/p/1`, at: start });
    await ask('PUT', `/highlights/${note}`, { document_id: saved, quote: 'q', note: 'x', at: start });
    // Saving on the desktop sets no reading clock. A slower phone can still read first.
    await ask('PATCH', `/documents/${copy}`, { progress: 0.5, at: start - 100 });
    await ask('PATCH', `/documents/${copy}`, { progress: 0, at: start - 50 });
    await ask('PATCH', `/documents/${copy}`, { progress: 0.5, at: start - 100 });
    // A merged note is as new as the edit that was merged.
    await ask('PATCH', `/highlights/${note}`, { note: 'y', note_was: '', at: start + 20 });
    await ask('PATCH', `/highlights/${note}`, { note: 'z', at: start + 10 });
    // A review only moves forward, whatever the request says of its own time.
    await ask('PATCH', `/highlights/${note}`, { reviewed_at: start + 30, at: start + 30 });
    await ask('PATCH', `/highlights/${note}`, { reviewed_at: start + 20, at: start + 40 });
    // A clock that is ahead counts as now, so it cannot win over what comes later.
    await ask('PATCH', `/documents/${copy}`, { seen: true, at: start + 2_000_000 });
    await ask('PATCH', `/documents/${copy}`, { seen: false, at: start + 1_000_000 });

    /** The same choices in every run. */
    const roll = mulberry32(1);
    const pick = <T>(from: readonly T[]): T => from[Math.floor(roll() * from.length)]!;
    const maybe = <T>(value: T) => (roll() < 0.5 ? value : undefined);
    /** Mostly the id of one that is there, else one that was used before, which may be gone, or a new one. */
    const oneOf = (there: Map<string, unknown>) => {
      const used: string[] = [];
      return () => {
        const id = roll() < 0.6 && there.size ? pick([...there.keys()]) : roll() < 0.5 && used.length ? pick(used) : uuidv7();
        used.push(id);
        return id;
      };
    };
    const document = oneOf(sim.documents);
    const highlight = oneOf(sim.highlights);
    const subscription = oneOf(sim.subscriptions);
    const at = () => start + Math.floor(roll() * 500);
    const ahead = () => (roll() < 0.1 ? Date.now() + Math.floor(roll() * 1_000_000) : at());
    const location = () => maybe(pick(['inbox', 'later', 'archive', 'feed']));
    const tags = () => maybe(pick([[], ['a'], ['a', ' a ', 'b'], ['', 'c']]));
    const words = () => maybe(pick(['', 'x', 'y', 'x\n\ny', 'z']));
    const steps: [share: number, () => [method: string, path: string, body?: unknown]][] = [
      [20, () => ['PUT', `/documents/${document()}`, { url: `${site.url}/${pick(['p/1', 'p/2', 'p/3', 'item/1', 'item/2'])}`, title: pick(['T', ' U ']), location: location(), tags: tags(), at: at() }]],
      [15, () => ['PATCH', `/documents/${document()}`, { location: location(), seen: maybe(roll() < 0.5), progress: maybe(pick([0, 0.5, 1, 2])), tags: tags(), at: ahead() }]],
      [7, () => ['POST', '/documents/seen', { ids: [document(), document()], seen: maybe(roll() < 0.5), at: ahead() }]],
      [8, () => ['DELETE', `/documents/${document()}`]],
      [15, () => ['PUT', `/highlights/${highlight()}`, { document_id: document(), quote: pick(['q', 'q', ' ']), note: words(), color: maybe('pink'), tags: tags(), at: at() }]],
      [25, () => ['PATCH', `/highlights/${highlight()}`, { note: words(), note_was: words(), color: maybe(pick(['blue', 'green'])), tags: tags(), reviewed_at: maybe(at()), at: ahead() }]],
      [8, () => ['DELETE', `/highlights/${highlight()}`]],
      [10, () => ['PUT', `/subscriptions/${subscription()}`, { feed_url: `${site.url}/${pick(['feed', 'feed', 'dead'])}`, title: maybe(' F '), folder: maybe(pick(['', 'N'])) }]],
      [5, () => ['PATCH', `/subscriptions/${subscription()}`, { title: maybe(pick(['', 'G'])), folder: maybe(pick(['', 'N'])) }]],
      [5, () => ['DELETE', `/subscriptions/${subscription()}`]],
    ];
    const bag = steps.flatMap(([share, step]) => Array.from({ length: share }, () => step));

    for (let i = 0; i < 600; i++) await ask(...pick(bag)());
    // Every kind of request was taken and refused in each way it can be.
    expect([...reached].sort()).toEqual([
      ...['DELETE documents 204', 'DELETE documents 404', 'DELETE highlights 204', 'DELETE highlights 404', 'DELETE subscriptions 204', 'DELETE subscriptions 404'],
      ...['PATCH documents 200', 'PATCH documents 400', 'PATCH documents 404', 'PATCH highlights 200', 'PATCH highlights 404', 'PATCH subscriptions 200', 'PATCH subscriptions 404'],
      ...['POST documents 204', 'PUT documents 200', 'PUT documents 201', 'PUT documents 400', 'PUT documents 404'],
      ...['PUT highlights 200', 'PUT highlights 201', 'PUT highlights 400', 'PUT highlights 404'],
      ...['PUT subscriptions 200', 'PUT subscriptions 201', 'PUT subscriptions 404', 'PUT subscriptions 502'],
    ]);

    await expectSameAnswer('GET', `/sync?cursor=${Math.max(cursors.real, cursors.sim) + 1}`);
    for (const empty of [false, true]) {
      cursors.real = cursors.sim = 0;
      await expectSameNews(empty ? 'starting empty' : 'starting over', empty);
    }
  } finally {
    await doppio.stop();
    site.close();
  }
});
