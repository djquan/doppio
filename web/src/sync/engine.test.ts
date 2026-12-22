import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Scope } from '../replica/events.ts';
import { findDocument } from '../replica/queries.ts';
import { closeReplica, openUserReplica } from '../replica/replica.ts';
import { makeDoc } from '../testing/factories.ts';
import { serve } from '../testing/http-server.ts';
import { ensureContent } from './content.ts';
import { createEngine } from './engine.ts';
import { createMutations } from './mutations.ts';
import { newClient, replicaSnapshot, mulberry32, type Client } from './testing/harness.ts';
import { SimServer, type Fault } from './testing/sim-server.ts';

const clients: Client[] = [];
afterEach(async () => {
  while (clients.length) await clients.pop()!.close();
});
async function connect(server: SimServer, now?: () => number) {
  const c = await newClient(server, now);
  clients.push(c);
  return c;
}

describe('the engine', () => {
  it('downloads everything on first run and shows it', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.saveDocument('d2', 'https://a.test/2');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    expect((await c.r.db.getAll('documents')).map((d) => d.id).sort()).toEqual(['d1', 'd2']);
    expect(c.engine.status.get().ready).toBe(true);
  });

  it('pages through a long bootstrap', async () => {
    const server = new SimServer();
    for (let i = 0; i < 1250; i++) server.external.saveDocument(`d${i}`, `https://a.test/${i}`);
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('documents')).toBe(1250);
    expect(server.requests.filter((r) => r.startsWith('GET /sync')).length).toBe(3);
  });

  it('shows a move at once and sends it later', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    expect((await c.r.db.get('documents', 'd1'))!.location).toBe('archive');
    expect(server.documents.get('d1')!.value.location).toBe('inbox');
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value.location).toBe('archive');
    expect(await c.r.db.count('outbox')).toBe(0);
  });

  it('keeps a pending change on top of what the server sends meanwhile', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    server.external.patchDocument('d1', { progress: 0.5 });
    server.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
    await c.engine.cycle({ force: true });
    const d = (await c.r.db.get('documents', 'd1'))!;
    expect(d.progress).toBe(0.5);
    expect(d.location).toBe('later');
    expect(await c.r.db.count('outbox')).toBe(1);
  });

  it('rewrites the id across the outbox when a save returns an existing document', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    await c.m.moveDocument(tempId, 'later');
    await c.m.createHighlight({ documentId: tempId, quote: 'q', anchor: null, color: 'pink' });
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', tempId)).toBeUndefined();
    expect(server.documents.get('server-id')!.value.location).toBe('later');
    expect([...server.highlights.values()].map((h) => h.value.document_id)).toEqual(['server-id']);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('shows a saved page once the server has fetched it, without being asked again', async () => {
    const server = new SimServer();
    server.fetchesSlowly = true;
    const c = await connect(server);
    const id = await c.m.saveUrl('https://a.test/slow');
    await c.engine.cycle({ force: true });
    expect((await c.r.db.get('documents', id))!.content_state).toBe('pending');
    server.external.finishFetch(id);
    await vi.waitFor(async () => expect((await c.r.db.get('documents', id))!.content_state).toBe('ready'));
  });

  it('stops asking about a page that is never fetched, and starts again for the next one', async () => {
    const server = new SimServer();
    server.fetchesSlowly = true;
    const c = await connect(server);
    const pulls = () => server.requests.filter((r) => r === 'GET /sync').length;
    const settled = async () => {
      let before = -1;
      while (before !== pulls()) {
        before = pulls();
        await new Promise((ok) => setTimeout(ok, 150));
      }
      return before;
    };
    await c.m.saveUrl('https://a.test/never');
    await c.engine.cycle({ force: true });
    const first = await settled();
    expect(first).toBe(1 + 6);
    await c.m.saveUrl('https://a.test/another');
    await c.engine.cycle({ force: true });
    expect(await settled()).toBe(first + 1 + 6);
  });

  it('pauses on 401 without losing the outbox, and resumes after', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    await c.m.setSeen(['d1'], false);
    server.fault = () => 'signed-out';
    await c.engine.cycle({ force: true });
    expect(c.engine.status.get().phase).toBe('signed-out');
    expect(await c.r.db.count('outbox')).toBe(2);
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect(c.engine.status.get().phase).toBe('idle');
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(server.documents.get('d1')!.value.location).toBe('archive');
  });

  it('drops a request that can never succeed, tells the person, and shows the truth', async () => {
    const server = new SimServer();
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    const id = await c.m.saveUrl('https://a.test/bad');
    expect(await c.r.db.get('documents', id)).toBeDefined();
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(await c.r.db.get('documents', id)).toBeUndefined();
    expect(c.notices.length).toBe(1);
  });

  it('tells the person when a feed cannot be reached and removes it', async () => {
    const server = new SimServer();
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.follow('https://dead.test/feed');
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('subscriptions')).toBe(0);
    expect(c.notices[0]).toMatch(/could not be reached/);
  });

  it('retries on a server error and does not drop the request', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    server.fault = () => 'server-error';
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('outbox')).toBe(1);
    expect(c.engine.status.get().phase).toBe('retrying');
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('outbox')).toBe(0);
  });

  it('treats a repeated delete as done', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    server.external.deleteDocument('d1');
    await c.m.deleteDocument('d1');
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(c.notices).toEqual([]);
  });

  it('bootstraps again on 410 and keeps the outbox', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.saveDocument('d2', 'https://a.test/2');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    server.fault = () => 'network';
    await c.engine.cycle({ force: true });
    server.fault = () => 'none';
    // The server is restored from an older backup: d2 is gone and its rev is far behind.
    server.documents.delete('d2');
    server.rev = 0;
    for (const row of server.documents.values()) row.rev = 0;
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', 'd2')).toBeUndefined();
    expect(server.documents.get('d1')!.value.location).toBe('later');
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('folds quick progress updates into one request', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    for (const p of [0.1, 0.2, 0.3]) await c.m.setProgress('d1', p);
    expect(await c.r.db.count('outbox')).toBe(1);
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value.progress).toBe(0.3);
  });

  it('shows the library in both tabs when only one of them did the first download', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const userId = `tabs-${Math.random()}`;
    const tabs = await Promise.all(
      [0, 1].map(async () => {
        const replica = await openUserReplica(userId);
        return { replica, engine: createEngine({ replica, fetch: server.fetch, base: 'http://doppio.test', notice: () => {} }) };
      }),
    );
    await Promise.all(tabs.map((t) => t.engine.cycle({ force: true })));
    expect(server.requests.filter((r) => r === 'GET /sync')).toHaveLength(1);
    await expect.poll(() => tabs.map((t) => t.engine.status.get().ready)).toEqual([true, true]);
    for (const t of tabs) {
      t.engine.stop();
      closeReplica(t.replica);
    }
  });

  it('restores both the place and the unread mark of a moved article', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value).toMatchObject({ location: 'archive', seen: true });
    await c.m.undoMove('d1', { location: 'inbox', seen: false });
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value).toMatchObject({ location: 'inbox', seen: false });
  });

  it('two tabs for one person never flush at once', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    await Promise.all([c.engine.cycle({ force: true }), c.engine.cycle({ force: true })]);
    expect(server.requests.filter((r) => r.startsWith('PATCH')).length).toBe(1);
  });
});

describe('a server that accepts connections and never answers', () => {
  async function hung() {
    const server = await serve(() => {});
    const r = await openUserReplica(`hung-${Math.random()}`);
    const engine = createEngine({ replica: r, fetch, base: server.url, notice: () => {}, patience: { quiet: 100, visiting: 100 } });
    const m = createMutations(r, () => {});
    return { r, engine, m, close: () => (engine.stop(), server.close(), closeReplica(r)) };
  }

  it('leaves the engine offline with the change still queued', async () => {
    const { r, engine, m, close } = await hung();
    await m.saveUrl('https://a.test/1');
    await engine.cycle({ force: true });
    expect(engine.status.get()).toMatchObject({ phase: 'offline', pending: 1 });
    expect(await r.db.count('documents')).toBe(1);
    close();
  });

  it('lets go of an article body that never comes', async () => {
    const { r, engine, close } = await hung();
    const doc = makeDoc();
    expect(await ensureContent(r, engine.api, doc)).toBe('offline');
    close();
  });
});

describe('edits that land while a request is in flight', () => {
  /** Run `edit` once, while the server holds the answer to the first progress update. */
  async function during(fault: Fault, edit: (c: Client) => Promise<void>) {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.setProgress('d1', 0.2);
    let done = false;
    server.fault = (req) => (req.method === 'PATCH' && !done ? fault : 'none');
    server.inFlight = async (req) => {
      if (req.method !== 'PATCH' || done) return;
      done = true;
      await edit(c);
    };
    await c.engine.cycle({ force: true });
    return { server, c };
  }

  it('keeps a newer progress when the request has to be retried', async () => {
    const { server, c } = await during('lost-response', (c) => c.m.setProgress('d1', 0.8));
    expect((await c.r.db.getAll('outbox')).map((e) => e.op)).toMatchObject([{ body: { progress: 0.8 } }]);
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value.progress).toBe(0.8);
    expect((await c.r.db.get('documents', 'd1'))!.progress).toBe(0.8);
  });

  it('still sends a newer progress when the older one was refused', async () => {
    const { server, c } = await during('refused', (c) => c.m.setProgress('d1', 0.8));
    expect(server.documents.get('d1')!.value.progress).toBe(0.8);
    expect((await c.r.db.get('documents', 'd1'))!.progress).toBe(0.8);
    expect(c.notices).toEqual([]);
  });

  it('sends a newer progress after the older one was taken', async () => {
    const { server, c } = await during('none', (c) => c.m.setProgress('d1', 0.8));
    expect(server.documents.get('d1')!.value.progress).toBe(0.8);
    expect(await c.r.db.count('outbox')).toBe(0);
  });
});

describe('a create that finds the row already there', () => {
  it('replaces a followed feed with the one that exists, and sends queued edits to it', async () => {
    const server = new SimServer();
    server.external.follow('server-sub', 'https://f.test/feed');
    const c = await connect(server);
    const tempId = await c.m.follow('https://f.test/feed');
    await c.m.editSubscription(tempId, { folder: 'News' });
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('subscriptions', tempId)).toBeUndefined();
    expect(server.subscriptions.get('server-sub')!.value.folder).toBe('News');
    expect(c.notices).toEqual([]);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('deleting a save that was never sent leaves the article that was already there alone', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    server.external.saveDocument('other', 'https://a.test/other');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    const highlight = await c.m.createHighlight({ documentId: tempId, quote: 'q', anchor: null, color: 'pink' });
    await c.m.editHighlight(highlight, { note: 'n' });
    await c.m.setDocumentTags(tempId, ['x']);
    await c.m.setSeen([tempId, 'other'], true);
    await c.m.deleteDocument(tempId);
    await c.engine.cycle({ force: true });
    expect(server.documents.get('server-id')?.value).toMatchObject({ seen: false, tags: [] });
    expect(server.documents.get('other')!.value.seen).toBe(true);
    expect(server.highlights.size).toBe(0);
    expect(c.notices).toEqual([]);
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('unfollowing a follow that was never sent leaves the feed that was already followed alone', async () => {
    const server = new SimServer();
    server.external.follow('server-sub', 'https://f.test/feed');
    const c = await connect(server);
    const tempId = await c.m.follow('https://f.test/feed');
    await c.m.unfollow(tempId);
    await c.engine.cycle({ force: true });
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    expect((await c.r.db.getAll('subscriptions')).map((s) => s.id)).toEqual(['server-sub']);
  });

  it('keeps showing a queued move and tags while they wait to be sent', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    await c.m.moveDocument(tempId, 'later');
    await c.m.setDocumentTags(tempId, ['x']);
    let whileSending: unknown;
    server.fault = (req) => (req.method === 'PATCH' ? 'lost-response' : 'none');
    server.inFlight = async (req) => {
      if (req.method === 'PATCH') whileSending = await c.r.db.get('documents', 'server-id');
    };
    const seen: Scope[] = [];
    c.r.bus.listen((s) => void seen.push(...s));
    await c.r.db.put('content', { document_id: tempId, content_id: 0, html: '', images: [], fetched_at: 0, opened_at: 0 });
    await c.engine.cycle({ force: true });
    expect(whileSending).toMatchObject({ location: 'later', tags: ['x'] });
    expect(seen).toContain('content');
  });

  it('sends an edit made on the temporary id after it was replaced to the real document', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    await c.engine.cycle({ force: true });
    await c.m.setDocumentTags(tempId, ['late']);
    await c.m.createHighlight({ documentId: tempId, quote: 'q', anchor: null, color: 'pink' });
    await c.engine.cycle({ force: true });
    expect(server.documents.get('server-id')!.value.tags).toEqual(['late']);
    expect([...server.highlights.values()].map((h) => h.value.document_id)).toEqual(['server-id']);
    expect(c.notices).toEqual([]);
    expect((await findDocument(c.r.db, tempId))!.id).toBe('server-id');
  });
});

it('keeps every highlight of a document with more than one page of them after a refused change', async () => {
  const server = new SimServer();
  server.external.saveDocument('d1', 'https://a.test/1');
  for (let i = 0; i < 450; i++) server.external.highlight(`h${i}`, 'd1');
  const c = await connect(server);
  await c.engine.cycle({ force: true });
  expect(await c.r.db.count('highlights')).toBe(450);
  await c.m.setDocumentTags('d1', ['x']);
  server.fault = (req) => (req.method === 'PATCH' ? 'refused' : 'none');
  await c.engine.cycle({ force: true });
  expect(await c.r.db.count('highlights')).toBe(450);
  expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
});

describe('a change the server keeps failing on', () => {
  const failing = (path: string) => (req: { method: string; path: string }): Fault => (req.method !== 'GET' && req.path === path ? 'server-error' : 'none');

  it('waits without holding up changes to other rows, and is sent once the server can take it', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.saveDocument('d2', 'https://a.test/2');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.setDocumentTags('d1', ['x']);
    const behindIt = await c.m.createHighlight({ documentId: 'd1', quote: 'one', anchor: null, color: 'pink' });
    await c.m.editHighlight(behindIt, { note: 'n' });
    const elsewhere = await c.m.createHighlight({ documentId: 'd2', quote: 'two', anchor: null, color: 'pink' });
    server.fault = failing('/documents/d1');
    server.external.patchDocument('d2', { tags: ['laptop'] });
    await c.engine.cycle({ force: true });

    expect([...server.highlights.keys()]).toEqual([elsewhere]);
    expect((await c.r.db.getAll('outbox')).map((e) => e.op.type)).toEqual(['patchDocument', 'putHighlight', 'patchHighlight']);
    expect(await c.r.db.get('documents', 'd2')).toMatchObject({ tags: ['laptop'] });
    expect(c.engine.status.get()).toMatchObject({ phase: 'retrying', pending: 3 });
    expect(c.engine.status.get().lastSyncedAt).not.toBeNull();
    expect(c.notices).toEqual([]);

    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect(server.highlights.get(behindIt)!.value.note).toBe('n');
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('does not send the whole queue at a server that fails on everything', async () => {
    const server = new SimServer();
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    for (let i = 0; i < 30; i++) await c.m.saveUrl(`https://a.test/${i}`);
    server.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
    await c.engine.cycle({ force: true });
    expect(server.requests.filter((r) => r.startsWith('PUT')).length).toBe(5);
    expect(await c.r.db.count('outbox')).toBe(30);
  });
});

it('without locks, a tab that finishes an old download late does not skip what the other tab fetched', async () => {
  const server = new SimServer();
  server.external.saveDocument('d1', 'https://a.test/1');
  const c = await connect(server);
  await c.engine.cycle({ force: true });
  const cursors: unknown[] = [];
  const watch = async () => void cursors.push(await c.r.db.get('meta', 'cursor'));
  server.external.saveDocument('d2', 'https://a.test/2');
  let late = true;
  c.r.bus.listen((scopes) => {
    // The other tab, whose write lands right after this one stored its page.
    if (!late || !scopes.includes('documents')) return;
    late = false;
    void c.r.db.put('meta', 1, 'cursor').then(watch);
  });
  await c.engine.cycle({ force: true });
  await expect.poll(() => cursors).toEqual([1]);
  expect(await c.r.db.get('meta', 'cursor')).toBe(1);
});

describe('a change that loses to a later one', () => {
  /** A phone whose clock runs behind the laptop's. */
  async function behind() {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.highlight('h1', 'd1');
    const c = await connect(server, () => (server.now += 1) - 1000);
    await c.engine.cycle({ force: true });
    server.now += 5000;
    return { server, c };
  }

  it('shows the place and tags the server kept', async () => {
    const { server, c } = await behind();
    server.external.patchDocument('d1', { location: 'archive', seen: true, tags: ['laptop'] });
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    await c.m.setDocumentTags('d1', ['phone']);
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', 'd1')).toMatchObject({ location: 'archive', tags: ['laptop'] });
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('shows the note the server kept', async () => {
    const { server, c } = await behind();
    server.external.patchHighlight('h1', { note: 'from the laptop' });
    await c.engine.cycle({ force: true });
    await c.m.editHighlight('h1', { note: 'from the phone' });
    await c.engine.cycle({ force: true });
    expect((await c.r.db.get('highlights', 'h1'))!.note).toBe('from the laptop');
  });

  it('keeps what is still waiting on top of the answer', async () => {
    const { server, c } = await behind();
    server.external.patchDocument('d1', { location: 'archive' });
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    server.inFlight = async (req) => {
      if (req.method !== 'PATCH') return;
      server.inFlight = () => {};
      await c.m.setDocumentTags('d1', ['typed meanwhile']);
      server.fault = () => 'network';
    };
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', 'd1')).toMatchObject({ location: 'archive', tags: ['typed meanwhile'] });
  });

  it('shows an article as unread when it was marked unread elsewhere while a read mark waited', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.setSeen(['d1'], true);
    server.now += 10;
    server.external.patchDocument('d1', { seen: false, tags: ['x'] });
    server.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', 'd1')).toMatchObject({ seen: true, tags: ['x'] });
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });
});

describe('convergence', () => {
  const faults: Fault[] = ['network', 'lost-response', 'hang', 'server-error'];
  const feeds = Array.from({ length: 5 }, (_, i) => `https://f.test/${i}`);
  const urls = Array.from({ length: 6 }, (_, i) => `https://a.test/${i}`).concat('https://a.test/bad');

  for (let seed = 1; seed <= 80; seed++) {
    it(`reaches the server state after random edits, syncs and failures (seed ${seed})`, async () => {
      const rng = mulberry32(seed);
      const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rng() * xs.length)]!;
      const server = new SimServer();
      for (let i = 0; i < 4; i++) server.external.saveDocument(`s${i}`, `https://a.test/${i}`);
      server.external.follow('f0', feeds[0]!);
      // Every third phone has a clock that is behind. The answer to a read mark does not say that it
      // lost to a clock ahead of it, so those phones do not send any.
      const late = seed % 3 === 0 ? 40 : 0;
      const c = await connect(server, () => (server.now += 1) - late);
      await c.engine.cycle({ force: true });
      server.inFlight = async (req) => {
        const docs = await c.r.db.getAll('documents');
        if (req.method !== 'GET' && docs.length && rng() < 0.3) await c.m.setProgress(pick(docs).id, Math.round(rng() * 100) / 100);
      };
      // Ids a screen may still hold after the row behind them was replaced.
      const heldDocs: string[] = [];
      const heldSubs: string[] = [];

      for (let step = 0; step < 45; step++) {
        server.now += 1 + Math.floor(rng() * 5);
        const docs = await c.r.db.getAll('documents');
        const hls = await c.r.db.getAll('highlights');
        const subs = await c.r.db.getAll('subscriptions');
        const held = heldDocs.length > 0 && rng() < 0.2;
        const doc = held ? { id: pick(heldDocs) } : docs.length ? pick(docs) : undefined;
        const subId = heldSubs.length > 0 && rng() < 0.3 ? pick(heldSubs) : subs.length ? pick(subs).id : undefined;
        const roll = rng();
        if (roll < 0.1) heldDocs.push(await c.m.saveUrl(pick(urls)));
        else if (roll < 0.2 && doc) await c.m.moveDocument(doc.id, pick(['inbox', 'later', 'archive'] as const));
        else if (roll < 0.28 && doc) await c.m.setSeen([doc.id], !late && rng() < 0.5);
        else if (roll < 0.33 && doc) await c.m.setProgress(doc.id, Math.round(rng() * 100) / 100);
        else if (roll < 0.4 && doc) await c.m.setDocumentTags(doc.id, rng() < 0.5 ? ['x'] : ['x', 'y']);
        else if (roll < 0.45 && doc) await c.m.deleteDocument(doc.id);
        else if (roll < 0.55 && doc) await c.m.createHighlight({ documentId: doc.id, quote: 'q' + step, anchor: null, color: pick(['yellow', 'green', 'blue', 'pink'] as const) });
        else if (roll < 0.6 && hls.length) await c.m.editHighlight(pick(hls).id, { note: 'n' + step });
        else if (roll < 0.63 && hls.length) await c.m.deleteHighlight(pick(hls).id);
        else if (roll < 0.67) heldSubs.push(await c.m.follow(rng() < 0.2 ? 'https://dead.test/f' : pick(feeds)));
        else if (roll < 0.7 && subId) await c.m.editSubscription(subId, { folder: pick(['', 'News', 'Tech']) });
        else if (roll < 0.72 && subId) await c.m.unfollow(subId);
        else if (roll < 0.78) server.external.patchDocument(pick([...server.documents.keys(), 's0']), { location: pick(['inbox', 'later', 'archive'] as const), seen: rng() < 0.5 });
        else if (roll < 0.8 && server.documents.size) server.external.deleteDocument(pick([...server.documents.keys()]));
        else if (roll < 0.81 && server.highlights.size) server.external.patchHighlight(pick([...server.highlights.keys()]), { note: 'laptop' + step });
        else if (roll < 0.82) server.external.saveDocument(`x${step}`, pick(urls.slice(0, 6)));
        else if (roll < 0.83) server.external.follow(`y${step}`, pick(feeds));
        else {
          server.fault = () => (rng() < 0.4 ? pick(faults) : 'none');
          await c.engine.cycle({ force: true });
        }
      }

      server.fault = () => 'none';
      server.inFlight = () => {};
      for (let i = 0; i < 4 && (await c.r.db.count('outbox')) > 0; i++) await c.engine.cycle({ force: true });
      await c.engine.cycle({ force: true });
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });
  }

  it('never loses a highlight the person made', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    const ids: string[] = [];
    for (let i = 0; i < 5; i++) ids.push(await c.m.createHighlight({ documentId: 'd1', quote: 'q' + i, anchor: null, color: 'blue' }));
    server.fault = () => 'lost-response';
    await c.engine.cycle({ force: true });
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect([...server.highlights.keys()].sort()).toEqual([...ids].sort());
  });
});
