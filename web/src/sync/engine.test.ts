import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Change } from '../api/types.ts';
import type { Scope } from '../replica/events.ts';
import { findDocument } from '../replica/queries.ts';
import { openReplica, VERSION } from '../replica/db.ts';
import { closeReplica, openUserReplica } from '../replica/replica.ts';
import { makeDoc } from '../testing/factories.ts';
import { serve } from '../testing/http-server.ts';
import { ensureContent } from './content.ts';
import { createEngine } from './engine.ts';
import { createMutations, HighlightGone } from './mutations.ts';
import { newClient, replicaSnapshot, mulberry32, type Client, type ClientOptions } from './testing/harness.ts';
import { SimServer, type Fault } from './testing/sim-server.ts';
import { sweepMissing } from './writes.ts';

const clients: Client[] = [];
afterEach(async () => {
  while (clients.length) await clients.pop()!.close();
});
async function connect(server: SimServer, options?: ClientOptions) {
  const c = await newClient(server, options);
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

  it('passes over a kind of change only a newer server knows, and reads it after the app was updated', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    const plain = server.fetch.bind(server);
    server.fetch = async (...args) => {
      const res = await plain(...args);
      if (!new Request(...args).url.includes('/sync')) return res;
      const page = (await res.json()) as { changes: unknown[] };
      return Response.json({ ...page, changes: [{ type: 'review', review: { id: 'r1' } }, ...page.changes] });
    };
    await c.engine.cycle({ force: true });
    expect(c.engine.status.get().phase).toBe('idle');
    expect((await c.r.db.getAllKeys('documents'))).toEqual(['d1']);

    server.fault = () => 'server-error';
    await c.m.moveDocument('d1', 'later');
    c.engine.stop();
    closeReplica(c.r);
    const updated = await openReplica(c.r.userId, () => {}, VERSION + 1);
    expect(await updated.get('meta', 'cursor')).toBe(0);
    expect(await updated.count('outbox')).toBe(1);
    expect((await updated.get('documents', 'd1'))!.location).toBe('later');
    updated.close();

    const troubles: string[] = [];
    await expect(openReplica(c.r.userId, (t) => troubles.push(t))).rejects.toThrow();
    expect(troubles).toEqual(['newer']);
  });

  it('hears on an empty device only of what was deleted after it began', async () => {
    const server = new SimServer();
    for (let i = 0; i < 900; i++) server.external.saveDocument(`d${i}`, `https://a.test/${i}`);
    for (let i = 0; i < 100; i++) server.external.deleteDocument(`d${i}`);
    const c = await connect(server);
    const plain = server.fetch.bind(server);
    const deleted: string[] = [];
    let pages = 0;
    server.fetch = async (...args) => {
      const res = await plain(...args);
      if (!new Request(...args).url.includes('/sync')) return res;
      const page = (await res.clone().json()) as { changes: Change[] };
      for (const change of page.changes) if (change.type === 'document_deleted') deleted.push(change.id);
      if (++pages === 1) server.external.deleteDocument('d100');
      return res;
    };
    await c.engine.cycle({ force: true });
    expect(pages).toBeGreaterThan(1);
    expect(deleted).toEqual(['d100']);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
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

  describe('a highlight made on an article that was removed elsewhere', () => {
    const quote = { quote: 'kept', anchor: null, color: 'yellow', note: 'made offline' } as const;

    async function removedWhileOffline() {
      const server = new SimServer();
      server.external.saveDocument('d1', 'https://a.test/1');
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      server.external.deleteDocument('d1');
      await c.m.createHighlight({ documentId: 'd1', ...quote });
      return { server, c };
    }

    it('brings the article back', async () => {
      const { server, c } = await removedWhileOffline();
      await c.engine.cycle({ force: true });
      expect(await c.r.db.get('documents', 'd1')).toBeDefined();
      expect((await c.r.db.getAll('highlights')).map((h) => h.note)).toEqual(['made offline']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('survives hearing of the removal before it could be sent', async () => {
      const { server, c } = await removedWhileOffline();
      server.fault = ({ method }) => (method === 'PUT' ? 'server-error' : 'none');
      await c.engine.cycle({ force: true });
      expect(await c.r.db.count('outbox')).toBe(1);
      server.fault = () => 'none';
      await c.engine.cycle({ force: true });
      expect((await c.r.db.getAll('highlights')).map((h) => h.note)).toEqual(['made offline']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('moves to the copy the person has by now', async () => {
      const { server, c } = await removedWhileOffline();
      server.external.saveDocument('d2', 'https://a.test/1');
      await c.engine.cycle({ force: true });
      expect((await c.r.db.getAll('highlights')).map((h) => h.document_id)).toEqual(['d2']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });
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

  describe('a highlight on an article that a restored backup does not have', () => {
    async function restoredWithout(url: string | null) {
      const server = new SimServer();
      server.external.saveDocument('old', 'https://a.test/old');
      const backup = server.rev;
      server.external.saveDocument('d1', 'https://a.test/1');
      server.external.patchDocument('d1', { location: 'later', tags: ['kept'], at: (server.now += 1) });
      if (url === null) server.documents.get('d1')!.value.url = null;
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      await c.m.setProgress('d1', 0.4);
      await c.m.createHighlight({ documentId: 'd1', quote: 'kept', anchor: null, color: 'yellow', note: 'mine' });
      server.documents.delete('d1');
      server.rev = backup;
      return { server, c };
    }

    it('saves the article again, so that nothing is lost', async () => {
      const { server, c } = await restoredWithout('https://a.test/1');
      await c.engine.cycle({ force: true });
      expect(server.documents.get('d1')!.value).toMatchObject({ url: 'https://a.test/1', location: 'later', tags: ['kept'], progress: 0.4 });
      expect([...server.highlights.values()].map((h) => h.value.note)).toEqual(['mine']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('waits when the server fails on saving the article', async () => {
      const { server, c } = await restoredWithout('https://a.test/1');
      server.fault = ({ method, path }) => (method === 'PUT' && path === '/documents/d1' ? 'server-error' : 'none');
      await c.engine.cycle({ force: true });
      expect(await c.r.db.count('outbox')).toBe(2);
      expect((await c.r.db.getAll('highlights')).map((h) => h.note)).toEqual(['mine']);
      server.fault = () => 'none';
      await c.engine.cycle({ force: true });
      expect([...server.highlights.values()].map((h) => h.value.note)).toEqual(['mine']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('joins the article if someone saved it again already', async () => {
      const { server, c } = await restoredWithout('https://a.test/1');
      server.external.saveDocument('d2', 'https://a.test/1');
      await c.engine.cycle({ force: true });
      expect([...server.highlights.values()].map((h) => h.value.document_id)).toEqual(['d2']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('keeps the quote and note for recovery when the article has no address to save', async () => {
      const { server, c } = await restoredWithout(null);
      await c.engine.cycle({ force: true });
      expect(c.notices.length).toBeGreaterThan(0);
      expect(c.handedBack).toEqual(['mine']);
      expect(await c.r.db.getAll('recovered')).toEqual([{ title: expect.any(String), quote: 'kept', note: 'mine', tags: [], color: 'yellow' }]);
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('keeps the latest offline note exactly once, and the other quote even without a note', async () => {
      const { c } = await restoredWithout(null);
      const [mark] = await c.r.db.getAll('highlights');
      await c.m.editNote(mark!.id, 'mine', 'edited offline');
      await c.m.createHighlight({ documentId: 'd1', quote: 'another', anchor: null, color: 'pink' });
      await c.engine.cycle({ force: true });
      await c.engine.cycle({ force: true });
      const copies = await c.r.db.getAll('recovered');
      expect(copies.map(({ quote, note }) => [quote, note]).sort()).toEqual([['another', ''], ['kept', 'edited offline']]);
      expect(await c.r.db.count('outbox')).toBe(0);
    });
  });

  describe('a restored backup that is older than the highlights on this device', () => {
    /** The next sync presents a cursor from the state that was lost. */
    const loseTheState = (server: SimServer, c: Client) => c.r.db.put('meta', server.rev + 1000, 'cursor');

    async function synced() {
      const server = new SimServer();
      server.external.saveDocument('d1', 'https://a.test/1');
      server.external.saveDocument('d2', 'https://a.test/2');
      server.external.highlight('h1', 'd1');
      server.external.highlight('h2', 'd2');
      server.now += 1;
      server.external.patchHighlight('h1', { note: 'one' });
      server.external.patchHighlight('h2', { note: 'two', tags: ['x'], color: 'pink' });
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      return { server, c };
    }

    async function restored() {
      const { server, c } = await synced();
      const before = await c.r.db.getAll('highlights');
      server.documents.delete('d2');
      server.highlights.clear();
      await loseTheState(server, c);
      return { server, c, before };
    }

    it('gives the server the highlights it lost, and the articles they are on', async () => {
      const { server, c, before } = await restored();
      await c.engine.cycle({ force: true });
      expect(server.snapshot().highlights).toEqual(before);
      expect([...server.documents.keys()].sort()).toEqual(['d1', 'd2']);
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('keeps the latest review whether the backup lost the highlight or just its review', async () => {
      const { server, c } = await synced();
      await c.m.markReviewed('h1');
      await c.m.markReviewed('h2');
      await c.engine.cycle({ force: true });
      const before = await c.r.db.getAll('highlights');
      server.highlights.delete('h1');
      const other = server.highlights.get('h2')!;
      other.value = { ...other.value, reviewed_at: 1, note: 'on the server' };
      await loseTheState(server, c);
      await c.engine.cycle({ force: true });
      expect(server.snapshot().highlights).toEqual([before[0], { ...before[1], note: 'on the server' }]);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(await c.r.db.count('outbox')).toBe(0);
    });

    it('does so when other changes to them are refused first', async () => {
      const { server, c } = await restored();
      await c.m.setProgress('d2', 0.5);
      await c.m.editHighlight('h2', { color: 'blue' });
      await c.m.editNote('h1', 'one', 'one, longer');
      await c.engine.cycle({ force: true });
      expect(server.highlights.get('h1')!.value.note).toBe('one, longer');
      expect(server.highlights.get('h2')!.value).toMatchObject({ note: 'two', color: 'blue', tags: ['x'] });
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('keeps them queued while the server cannot take them', async () => {
      const { server, c, before } = await restored();
      server.fault = ({ method }) => (method === 'PUT' ? 'server-error' : 'none');
      await c.engine.cycle({ force: true });
      expect(await c.r.db.getAll('highlights')).toEqual(before);
      server.fault = () => 'none';
      await c.engine.cycle({ force: true });
      expect(server.snapshot().highlights).toEqual(before);
    });

    it('gives back a book from Kindle, with a note that has no quote and all that was done here', async () => {
      const server = new SimServer();
      const backup = server.rev;
      server.external.book('b1', 'Small Gears');
      server.external.highlight('h1', 'b1', { quote: 'patience', note: 'mine', tags: ['oil'], color: 'pink' });
      server.external.highlight('h2', 'b1', { quote: '', note: 'alone' });
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      server.documents.clear();
      server.highlights.clear();
      server.rev = backup;
      await loseTheState(server, c);
      await c.engine.cycle({ force: true });
      expect(server.documents.get('b1')!.value).toMatchObject({ kind: 'book', title: 'Small Gears', tags: ['kept'] });
      expect(server.highlights.get('h1')!.value).toMatchObject({ quote: 'patience', note: 'mine', tags: ['oil'], color: 'pink' });
      expect(server.highlights.get('h2')!.value).toMatchObject({ quote: '', note: 'alone' });
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('keeps what was done here when Kindle was read again before this device was heard', async () => {
      const server = new SimServer();
      const readKindle = () => {
        server.external.book('b1', 'Small Gears', []);
        server.external.fromKindle('h1', 'b1', 'from Kindle');
        server.external.fromKindle('h2', 'b1', 'from Kindle');
      };
      readKindle();
      server.now += 1;
      server.external.patchDocument('b1', { tags: ['shelf'] });
      server.external.patchHighlight('h1', { note: 'mine', tags: ['oil'], color: 'pink' });
      server.external.patchHighlight('h2', { note: 'old', tags: ['old'] });
      const [c, other] = [await connect(server), await connect(server)];
      for (const each of [c, other]) await each.engine.cycle({ force: true });
      server.documents.clear();
      server.highlights.clear();
      readKindle();
      server.now += 1;
      server.external.patchHighlight('h2', { note: 'newer', tags: ['newer'] });
      for (const each of [c, other]) {
        await loseTheState(server, each);
        await each.engine.cycle({ force: true });
      }
      expect(server.highlights.get('h1')!.value).toMatchObject({ note: 'mine', tags: ['oil'], color: 'pink' });
      expect(server.documents.get('b1')!.value.tags).toEqual(['shelf']);
      expect(server.highlights.get('h2')!.value).toMatchObject({ note: 'newer\n\nold', tags: ['newer'] });
      expect(await replicaSnapshot(other.r)).toEqual(server.snapshot());
      expect(await c.r.db.count('outbox')).toBe(0);
      const { rev } = server;
      await c.engine.cycle({ force: true });
      expect(server.rev).toBe(rev);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('keeps book tags when Kindle is read while highlights are waiting to be restored', async () => {
      const server = new SimServer();
      server.external.book('b1', 'Small Gears', ['machines']);
      server.external.fromKindle('h1', 'b1', 'from Kindle');
      const c = await connect(server);
      await c.engine.cycle({ force: true });

      server.documents.clear();
      server.highlights.clear();
      await sweepMissing(c.r, { documents: new Set(), highlights: new Set(), subscriptions: new Set() }, server.rev);
      server.external.book('b1', 'Small Gears', []);
      server.external.fromKindle('h1', 'b1', 'from Kindle');
      await c.engine.cycle({ force: true });

      expect(server.documents.get('b1')!.value.tags).toEqual(['machines']);
      expect(server.highlights.size).toBe(1);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('silently accepts a tagged Kindle book deleted before the restored backup', async () => {
      const server = new SimServer();
      server.external.book('b1', 'Small Gears', ['machines']);
      server.external.fromKindle('h1', 'b1', 'from Kindle');
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      server.external.deleteDocument('b1');
      await loseTheState(server, c);
      await c.engine.cycle({ force: true });
      expect(server.documents.size).toBe(0);
      expect(server.highlights.size).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('keeps what was typed on a note without a quote that was deleted elsewhere', async () => {
      const server = new SimServer();
      server.external.book('b1', 'Small Gears');
      server.external.highlight('h1', 'b1', { quote: '', note: 'alone' });
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      await c.m.editNote('h1', 'alone', 'alone, and longer');
      server.external.deleteHighlight('h1');
      await c.engine.cycle({ force: true });
      expect([...server.highlights.values()].map((h) => h.value.note)).toEqual(['alone, and longer']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });

    it('accepts without a word that a highlight was deleted, alone or with its article', async () => {
      const { server, c } = await synced();
      server.external.deleteHighlight('h1');
      server.external.deleteDocument('d2');
      await loseTheState(server, c);
      await c.engine.cycle({ force: true });
      expect(server.highlights.size).toBe(0);
      expect([...server.documents.keys()]).toEqual(['d1']);
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await c.r.db.count('recovered')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it('keeps both notes when two devices bring back different ones', async () => {
      const { server, c: phone } = await synced();
      server.external.patchHighlight('h1', { note: 'one, longer', at: (server.now += 1) });
      const laptop = await connect(server);
      await laptop.engine.cycle({ force: true });
      server.highlights.clear();
      await loseTheState(server, laptop);
      server.fault = ({ method }) => (method === 'PUT' ? 'server-error' : 'none');
      await laptop.engine.cycle({ force: true });
      server.fault = () => 'none';
      await loseTheState(server, phone);
      for (const c of [phone, laptop, phone]) await c.engine.cycle({ force: true });
      expect([...server.highlights.keys()].sort()).toEqual(['h1', 'h2']);
      expect(server.highlights.get('h1')!.value.note).toBe('one\n\none, longer');
      for (const c of [phone, laptop]) expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });
  });

  it('adds only the latest text when a returned highlight was edited before it was sent', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.highlight('h1', 'd1');
    server.external.patchHighlight('h1', { note: 'mine' });
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    server.highlights.clear();
    await c.r.db.put('meta', server.rev + 1000, 'cursor');
    server.fault = ({ method }) => (method === 'PUT' ? 'server-error' : 'none');
    await c.engine.cycle({ force: true });
    await c.m.editNote('h1', 'mine', 'mine, edited');
    server.external.highlight('h1', 'd1');
    server.external.patchHighlight('h1', { note: 'theirs', at: (server.now += 1) });
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect(server.highlights.get('h1')!.value.note).toBe('theirs\n\nmine, edited');
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('keeps only the last passage offline and clears it on a later percentage-only update', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    const content_id = server.documents.get('d1')!.value.content_id;
    const last = { content_id, offset: 25 };
    await c.m.setProgress('d1', 0.2, { content_id, offset: 9 });
    await c.m.setProgress('d1', 0.3, last);
    expect((await c.r.db.get('documents', 'd1'))?.reading_position).toEqual(last);
    expect(await c.r.db.count('outbox')).toBe(1);
    await c.engine.cycle({ force: true });
    expect(server.documents.get('d1')!.value.reading_position).toEqual(last);
    await c.m.setProgress('d1', 0.6);
    expect((await c.r.db.get('documents', 'd1'))?.reading_position).toBeUndefined();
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

  describe('a change made in one tab while another one reads', () => {
    async function changedDuringThePull() {
      const server = new SimServer();
      server.external.saveDocument('d1', 'https://a.test/1');
      const reading = await connect(server);
      const other = await connect(server, { userId: reading.r.userId });
      await reading.engine.cycle({ force: true });
      server.inFlight = async ({ path }) => {
        if (path !== '/sync') return;
        server.inFlight = () => {};
        await other.m.moveDocument('d1', 'archive');
        await other.engine.cycle();
      };
      server.requests.length = 0;
      return { server, reading };
    }

    it('is sent by the tab that was reading', async () => {
      const { server, reading } = await changedDuringThePull();
      await reading.engine.cycle({ force: true });
      expect(server.documents.get('d1')!.value.location).toBe('archive');
      expect(reading.engine.status.get()).toMatchObject({ phase: 'idle', pending: 0 });
    });

    it('is tried once and then waits if the server fails on it', async () => {
      const { server, reading } = await changedDuringThePull();
      server.fault = ({ method }) => (method === 'PATCH' ? 'server-error' : 'none');
      await reading.engine.cycle({ force: true });
      expect(server.requests).toEqual(['GET /sync', 'PATCH /documents/d1', 'GET /sync']);
      expect(reading.engine.status.get()).toMatchObject({ phase: 'retrying', pending: 1 });
    });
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
    const engine = createEngine({ replica: r, fetch, base: server.url, notice: () => {}, patience: { quiet: 100, visiting: 100, sending: 100 } });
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

describe('trying again after a failure', () => {
  const moves = (server: SimServer) => server.requests.filter((r) => r.startsWith('PATCH')).length;

  it('happens by itself although the clock was set back', async () => {
    const start = Date.now();
    vi.useFakeTimers({ toFake: ['Date'], now: start + 3_600_000 });
    try {
      const server = new SimServer();
      server.external.saveDocument('d1', 'https://a.test/1');
      const c = await connect(server);
      await c.engine.cycle({ force: true });
      await c.m.moveDocument('d1', 'archive');
      server.fault = () => 'network';
      await c.engine.cycle({ force: true });
      server.fault = () => 'none';
      vi.setSystemTime(start);
      await vi.waitFor(() => expect(server.documents.get('d1')!.value.location).toBe('archive'), 4000);
    } finally {
      vi.useRealTimers();
    }
  });

  it('is left to the timer while it runs, unless the person comes back', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    server.fault = () => 'server-error';
    await c.engine.cycle({ force: true });
    await c.engine.cycle();
    expect(moves(server)).toBe(1);
    await c.engine.cycle({ force: true });
    expect(moves(server)).toBe(2);
  });

  it('takes a second again once everything arrived, however long the last trouble was', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await connect(server);
    server.fault = () => 'network';
    for (let i = 0; i < 5; i++) await c.engine.cycle({ force: true });
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'archive');
    server.fault = () => 'network';
    await c.engine.cycle({ force: true });
    server.fault = () => 'none';
    await vi.waitFor(() => expect(server.documents.get('d1')!.value.location).toBe('archive'), 4000);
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

  it('follows an article that got a new id more than once', async () => {
    const server = new SimServer();
    server.external.saveDocument('first', 'https://a.test/same');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    await c.engine.cycle({ force: true });

    server.documents.delete('first');
    server.external.saveDocument('second', 'https://a.test/same');
    await c.m.createHighlight({ documentId: tempId, quote: 'one', anchor: null, color: 'pink' });
    await c.engine.cycle({ force: true });
    await c.m.createHighlight({ documentId: tempId, quote: 'two', anchor: null, color: 'pink' });
    await c.engine.cycle({ force: true });

    expect([...server.highlights.values()].map((h) => [h.value.quote, h.value.document_id])).toEqual([
      ['one', 'second'],
      ['two', 'second'],
    ]);
    expect((await findDocument(c.r.db, tempId))?.id).toBe('second');
    expect(c.notices).toEqual([]);
  });

  it('deleting a save that was never sent leaves the article that was already there alone', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    server.external.saveDocument('other', 'https://a.test/other');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    const highlight = await c.m.createHighlight({ documentId: tempId, quote: 'q', anchor: null, color: 'pink' });
    await c.m.editNote(highlight, '', 'n');
    await c.m.setDocumentTags(tempId, { before: [], tags: ['x'] });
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
    await c.m.setDocumentTags(tempId, { before: [], tags: ['x'] });
    let whileSending: unknown;
    server.fault = (req) => (req.method === 'PATCH' ? 'lost-response' : 'none');
    server.inFlight = async (req) => {
      if (req.method === 'PATCH') whileSending = await c.r.db.get('documents', 'server-id');
    };
    const seen: Scope[] = [];
    c.r.bus.listen((s) => void seen.push(...s));
    await c.r.db.put('content', { document_id: tempId, content_id: 0, html: '' });
    await c.r.db.put('contentInfo', { document_id: tempId, content_id: 0, images: [], page_images: [], opened_at: 0 });
    await c.engine.cycle({ force: true });
    expect(whileSending).toMatchObject({ location: 'later', tags: ['x'] });
    expect(seen).toContain('content');
    expect(await c.r.db.get('content', tempId)).toBeUndefined();
    expect(await c.r.db.get('contentInfo', tempId)).toBeUndefined();
  });

  it('sends an edit made on the temporary id after it was replaced to the real document', async () => {
    const server = new SimServer();
    server.external.saveDocument('server-id', 'https://a.test/same');
    const c = await connect(server);
    const tempId = await c.m.saveUrl('https://a.test/same');
    await c.engine.cycle({ force: true });
    await c.m.setDocumentTags(tempId, { before: [], tags: ['late'] });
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
  await c.m.setDocumentTags('d1', { before: [], tags: ['x'] });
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
    await c.m.setDocumentTags('d1', { before: [], tags: ['x'] });
    const behindIt = await c.m.createHighlight({ documentId: 'd1', quote: 'one', anchor: null, color: 'pink' });
    await c.m.editNote(behindIt, '', 'n');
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

  /** Moves of five articles that the server fails on, and whatever `then` queues behind them. */
  async function fiveFailing(then: (c: Client) => Promise<unknown>) {
    const server = new SimServer();
    for (let i = 0; i < 7; i++) server.external.saveDocument(`d${i}`, `https://a.test/${i}`);
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    for (let i = 0; i < 5; i++) await c.m.moveDocument(`d${i}`, 'later');
    await then(c);
    server.fault = ({ method, path }) => (method === 'PATCH' && /d[0-4]$/.test(path) ? 'server-error' : 'none');
    server.requests.length = 0;
    const attempt = async () => {
      const before = server.requests.length;
      await c.engine.cycle({ force: true });
      return server.requests.slice(before).filter((r) => !r.startsWith('GET'));
    };
    return { server, c, attempt };
  }

  it('does not hold up a later change for ever when five of them come first', async () => {
    const { server, c, attempt } = await fiveFailing((c) => c.m.moveDocument('d5', 'archive'));
    const failing = [0, 1, 2, 3, 4].map((i) => `PATCH /documents/d${i}`);
    expect(await attempt()).toEqual(failing);
    expect(await attempt()).toEqual(['PATCH /documents/d5', ...failing]);
    expect(server.documents.get('d5')!.value.location).toBe('archive');
    await c.m.moveDocument('d6', 'archive');
    expect(await attempt()).toEqual(['PATCH /documents/d6', ...failing]);
    expect(await c.r.db.count('outbox')).toBe(5);

    server.fault = () => 'none';
    expect(await attempt()).toEqual(failing);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('still goes before every later change to the same rows', async () => {
    let highlight = '';
    const { server, c, attempt } = await fiveFailing(async (c) => {
      await c.m.moveDocument('d5', 'archive');
      highlight = await c.m.createHighlight({ documentId: 'd0', quote: 'q', anchor: null, color: 'pink' });
      await c.m.editNote(highlight, '', 'n');
    });
    await attempt();
    await attempt();
    expect(server.documents.get('d5')!.value.location).toBe('archive');
    expect(server.highlights.size).toBe(0);

    server.fault = () => 'none';
    const sameRows = ['PATCH /documents/d0', `PUT /highlights/${highlight}`, `PATCH /highlights/${highlight}`];
    expect((await attempt()).filter((r) => sameRows.includes(r))).toEqual(sameRows);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('comes round again when more of them fail than one attempt takes', async () => {
    const server = new SimServer();
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    for (let i = 0; i < 12; i++) await c.m.saveUrl(`https://a.test/${i}`);
    const queued = (await c.r.db.getAll('outbox')).map((e) => `PUT /documents/${(e.op as { id: string }).id}`);
    server.fault = ({ method }) => (method === 'GET' ? 'none' : 'server-error');
    server.requests.length = 0;
    for (let i = 0; i < 3; i++) await c.engine.cycle({ force: true });
    expect(server.requests.filter((r) => r.startsWith('PUT'))).toEqual([...queued, ...queued.slice(0, 3)]);
  });

  it('keeps an article that was deleted and then saved again, although the save overtook the deletion', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.highlight('h1', 'd1');
    server.external.follow('s1', 'https://f.test/1');
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.deleteDocument('d1');
    await c.m.saveUrl('https://a.test/1');
    await c.m.unfollow('s1');
    await c.m.follow('https://f.test/1');
    server.fault = ({ method }) => (method === 'DELETE' ? 'server-error' : 'none');
    await c.engine.cycle({ force: true });
    server.fault = () => 'none';
    await c.engine.cycle({ force: true });
    expect([...server.documents.values()].map((d) => d.value.url)).toEqual(['https://a.test/1']);
    expect([...server.highlights.keys()]).toEqual(['h1']);
    expect([...server.subscriptions.values()].map((s) => s.value.feed_url)).toEqual(['https://f.test/1']);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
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
    const c = await connect(server, { now: () => (server.now += 1) - 1000 });
    await c.engine.cycle({ force: true });
    server.now += 5000;
    return { server, c };
  }

  it('shows the place and tags the server kept', async () => {
    const { server, c } = await behind();
    server.external.patchDocument('d1', { location: 'archive', seen: true, tags: ['laptop'] });
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    await c.m.setDocumentTags('d1', { before: ['laptop'], tags: ['phone'] });
    await c.engine.cycle({ force: true });
    expect(await c.r.db.get('documents', 'd1')).toMatchObject({ location: 'archive', tags: ['laptop'] });
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('does not lose a note to a clock that is ahead', async () => {
    const { server, c } = await behind();
    server.external.patchHighlight('h1', { note: 'from the laptop' });
    await c.engine.cycle({ force: true });
    await c.m.editNote('h1', 'from the laptop', 'changed on the phone');
    await c.engine.cycle({ force: true });
    expect(server.highlights.get('h1')!.value.note).toBe('changed on the phone');
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('keeps what is still waiting on top of the answer', async () => {
    const { server, c } = await behind();
    server.external.patchDocument('d1', { location: 'archive' });
    await c.engine.cycle({ force: true });
    await c.m.moveDocument('d1', 'later');
    server.inFlight = async (req) => {
      if (req.method !== 'PATCH') return;
      server.inFlight = () => {};
      await c.m.setDocumentTags('d1', { before: [], tags: ['typed meanwhile'] });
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

  it('shows an article as read when a mark as unread was older than the one elsewhere', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const behind = await connect(server, { now: () => server.now - 50 });
    server.now += 100;
    server.external.patchDocument('d1', { seen: true });
    server.now += 10;
    await behind.engine.cycle({ force: true });
    await behind.m.setSeen(['d1'], false);
    expect((await behind.r.db.get('documents', 'd1'))!.seen).toBe(false);
    await behind.engine.cycle({ force: true });
    expect((await behind.r.db.get('documents', 'd1'))!.seen).toBe(true);
    expect(await replicaSnapshot(behind.r)).toEqual(server.snapshot());
  });

  it('takes back a mark on many articles without reading each of them again', async () => {
    const server = new SimServer();
    const ids = Array.from({ length: 300 }, (_, i) => `d${i}`);
    for (const id of ids) server.external.saveDocument(id, `https://a.test/${id}`);
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    await c.m.setSeen(ids, true);
    server.inFlight = async (req) => {
      if (req.path !== '/sync') return;
      server.inFlight = () => {};
      await c.m.setSeen(ids, false);
    };
    server.requests.length = 0;
    await c.engine.cycle({ force: true });
    await c.engine.cycle({ force: true });
    expect(server.requests.filter((r) => r !== 'GET /sync')).toEqual(['POST /documents/seen', 'POST /documents/seen']);
    expect([...server.documents.values()].filter((d) => d.value.seen)).toEqual([]);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });
});

describe('a note that changed on two devices', () => {
  async function twoDevices() {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.highlight('h1', 'd1');
    const laptop = await connect(server);
    // Its clock is a minute behind.
    const phone = await connect(server, { now: () => (server.now += 1) - 60_000 });
    await laptop.engine.cycle({ force: true });
    await phone.engine.cycle({ force: true });
    const notes = async () => {
      const shown = await Promise.all([laptop, phone].map(async (c) => (await c.r.db.get('highlights', 'h1'))!.note));
      return [server.highlights.get('h1')!.value.note, ...shown];
    };
    return { server, laptop, phone, notes };
  }

  it('ends up with both texts everywhere', async () => {
    const { laptop, phone, notes } = await twoDevices();
    await laptop.m.editNote('h1', '', 'from the laptop');
    await phone.m.editNote('h1', '', 'from the phone');
    for (const c of [laptop, phone, laptop]) await c.engine.cycle({ force: true });
    const both = 'from the laptop\n\nfrom the phone';
    expect(await notes()).toEqual([both, both, both]);
    expect([...laptop.notices, ...phone.notices]).toEqual([]);
  });

  it('counts several edits made offline as one text', async () => {
    const { laptop, phone, notes } = await twoDevices();
    await laptop.m.editNote('h1', '', 'from the laptop');
    await laptop.engine.cycle({ force: true });
    await phone.m.editNote('h1', '', 'one');
    await phone.m.editNote('h1', 'one', 'one two');
    await phone.m.editNote('h1', 'one two', 'one two three');
    for (const c of [phone, laptop]) await c.engine.cycle({ force: true });
    const both = 'from the laptop\n\none two three';
    expect(await notes()).toEqual([both, both, both]);
  });

  it('shows both texts once while an edit waits, however often it syncs', async () => {
    const { server, laptop, phone, notes } = await twoDevices();
    await laptop.m.editNote('h1', '', 'from the laptop');
    await laptop.engine.cycle({ force: true });
    await phone.m.editNote('h1', '', 'one');
    await phone.m.editNote('h1', 'one', 'two');
    server.fault = ({ method }) => (method === 'PATCH' ? 'server-error' : 'none');
    const both = 'from the laptop\n\ntwo';
    for (let i = 0; i < 3; i++) {
      server.external.patchDocument('d1', { tags: [`t${i}`], at: (server.now += 1) });
      await phone.engine.cycle({ force: true });
      expect((await notes())[2]).toBe(both);
    }
    await phone.m.editNote('h1', both, 'put together');
    server.fault = () => 'none';
    for (const c of [phone, laptop]) await c.engine.cycle({ force: true });
    expect(await notes()).toEqual(['put together', 'put together', 'put together']);
  });

  it('does not repeat a text whose answer was lost', async () => {
    const { server, laptop, phone, notes } = await twoDevices();
    await laptop.m.editNote('h1', '', 'from the laptop');
    await laptop.engine.cycle({ force: true });
    await phone.m.editNote('h1', '', 'from the phone');
    server.fault = ({ method }) => (method === 'PATCH' ? 'lost-response' : 'none');
    await phone.engine.cycle({ force: true });
    server.fault = () => 'none';
    for (const c of [phone, laptop]) await c.engine.cycle({ force: true });
    const both = 'from the laptop\n\nfrom the phone';
    expect(await notes()).toEqual([both, both, both]);
  });
});

describe('a change to a highlight that was deleted elsewhere', () => {
  async function synced() {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.highlight('h1', 'd1');
    server.now += 1;
    server.external.patchHighlight('h1', { note: 'old', tags: ['x'] });
    const c = await connect(server);
    await c.engine.cycle({ force: true });
    return { server, c };
  }

  for (const what of ['article', 'highlight'] as const) {
    const removeElsewhere = (server: SimServer) =>
      what === 'article' ? server.external.deleteDocument('d1') : server.external.deleteHighlight('h1');

    it(`keeps a typed note when the ${what} was deleted`, async () => {
      const { server, c } = await synced();
      await c.m.editNote('h1', 'old', 'typed offline');
      await c.m.editHighlight('h1', { color: 'blue' });
      removeElsewhere(server);
      await c.engine.cycle({ force: true });
      expect([...server.highlights.values()].map((h) => h.value)).toMatchObject([
        { document_id: 'd1', quote: 'h1', note: 'typed offline', color: 'blue', tags: ['x'] },
      ]);
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it(`keeps a typed note when it hears that the ${what} was deleted before it could send`, async () => {
      const { server, c } = await synced();
      await c.m.editNote('h1', 'old', 'typed offline');
      removeElsewhere(server);
      server.fault = ({ method }) => (method === 'GET' ? 'none' : 'server-error');
      await c.engine.cycle({ force: true });
      expect(await c.r.db.count('outbox')).toBe(1);
      server.fault = () => 'none';
      await c.engine.cycle({ force: true });
      expect([...server.highlights.values()].map((h) => h.value.note)).toEqual(['typed offline']);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
      expect(c.notices).toEqual([]);
    });

    it(`leaves the highlight deleted when the ${what} was deleted and only its color changed`, async () => {
      const { server, c } = await synced();
      await c.m.editHighlight('h1', { color: 'blue' });
      removeElsewhere(server);
      await c.engine.cycle({ force: true });
      expect(server.highlights.size).toBe(0);
      expect(await c.r.db.count('outbox')).toBe(0);
      expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    });
  }

  it('says nothing when a highlight that was reviewed here is gone', async () => {
    const { server, c } = await synced();
    await c.m.markReviewed('h1');
    server.external.deleteHighlight('h1');
    await c.engine.cycle({ force: true });
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
    expect(c.notices).toEqual([]);
  });

  it('sends what is typed next to the highlight that was made again', async () => {
    const { server, c } = await synced();
    await c.m.editNote('h1', 'old', 'typed');
    server.external.deleteHighlight('h1');
    await c.engine.cycle({ force: true });
    expect(await c.m.editNote('h1', 'typed', 'typed more')).toBe('typed more');
    await c.engine.cycle({ force: true });
    expect([...server.highlights.values()].map((h) => h.value.note)).toEqual(['typed more']);
    await c.m.deleteHighlight('h1');
    await c.engine.cycle({ force: true });
    expect(server.highlights.size).toBe(0);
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
      const c = await connect(server, { now: () => (server.now += 1) - late, patience: 15 });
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
        else if (roll < 0.4 && doc) await c.m.setDocumentTags(doc.id, { before: 'tags' in doc ? doc.tags : [], tags: rng() < 0.5 ? ['x'] : ['x', 'y'] });
        else if (roll < 0.45 && doc) await c.m.deleteDocument(doc.id);
        else if (roll < 0.55 && doc) await c.m.createHighlight({ documentId: doc.id, quote: 'q' + step, anchor: null, color: pick(['yellow', 'green', 'blue', 'pink'] as const) });
        else if (roll < 0.6 && hls.length) {
          // A sync that runs by itself may have removed the highlight a moment ago.
          const h = pick(hls);
          await c.m.editNote(h.id, rng() < 0.3 ? '' : h.note, 'n' + step).catch((e) => expect(e).toBeInstanceOf(HighlightGone));
        }
        else if (roll < 0.615 && hls.length) await c.m.markReviewed(pick(hls).id);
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
