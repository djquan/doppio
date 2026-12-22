import { afterEach, describe, expect, it } from 'vitest';
import { newClient, replicaSnapshot, mulberry32, type Client } from './testing/harness.ts';
import { SimServer, type Fault } from './testing/sim-server.ts';

const clients: Client[] = [];
afterEach(async () => {
  while (clients.length) await clients.pop()!.close();
});
async function connect(server: SimServer) {
  const c = await newClient(server);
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

describe('convergence', () => {
  const faults: Fault[] = ['network', 'lost-response', 'server-error'];
  const urls = Array.from({ length: 6 }, (_, i) => `https://a.test/${i}`).concat('https://a.test/bad');

  for (let seed = 1; seed <= 40; seed++) {
    it(`reaches the server state after random edits, syncs and failures (seed ${seed})`, async () => {
      const rng = mulberry32(seed);
      const pick = <T>(xs: readonly T[]): T => xs[Math.floor(rng() * xs.length)]!;
      const server = new SimServer();
      for (let i = 0; i < 4; i++) server.external.saveDocument(`s${i}`, `https://a.test/${i}`);
      const c = await connect(server);
      await c.engine.cycle({ force: true });

      for (let step = 0; step < 45; step++) {
        server.now += 1 + Math.floor(rng() * 5);
        const docs = await c.r.db.getAll('documents');
        const hls = await c.r.db.getAll('highlights');
        const subs = await c.r.db.getAll('subscriptions');
        const doc = docs.length ? pick(docs) : undefined;
        const roll = rng();
        if (roll < 0.1) await c.m.saveUrl(pick(urls));
        else if (roll < 0.2 && doc) await c.m.moveDocument(doc.id, pick(['inbox', 'later', 'archive'] as const));
        else if (roll < 0.28 && doc) await c.m.setSeen([doc.id], rng() < 0.5);
        else if (roll < 0.33 && doc) await c.m.setProgress(doc.id, Math.round(rng() * 100) / 100);
        else if (roll < 0.4 && doc) await c.m.setDocumentTags(doc.id, rng() < 0.5 ? ['x'] : ['x', 'y']);
        else if (roll < 0.45 && doc) await c.m.deleteDocument(doc.id);
        else if (roll < 0.55 && doc) await c.m.createHighlight({ documentId: doc.id, quote: 'q' + step, anchor: null, color: pick(['yellow', 'green', 'blue', 'pink'] as const) });
        else if (roll < 0.6 && hls.length) await c.m.editHighlight(pick(hls).id, { note: 'n' + step });
        else if (roll < 0.63 && hls.length) await c.m.deleteHighlight(pick(hls).id);
        else if (roll < 0.67) await c.m.follow(rng() < 0.2 ? 'https://dead.test/f' : `https://f.test/${step}`);
        else if (roll < 0.7 && subs.length) await c.m.editSubscription(pick(subs).id, { folder: pick(['', 'News', 'Tech']) });
        else if (roll < 0.72 && subs.length) await c.m.unfollow(pick(subs).id);
        else if (roll < 0.78) server.external.patchDocument(pick([...server.documents.keys(), 's0']), { location: pick(['inbox', 'later', 'archive'] as const), seen: rng() < 0.5 });
        else if (roll < 0.8 && server.documents.size) server.external.deleteDocument(pick([...server.documents.keys()]));
        else if (roll < 0.83) server.external.saveDocument(`x${step}`, pick(urls.slice(0, 6)));
        else {
          server.fault = () => (rng() < 0.4 ? pick(faults) : 'none');
          await c.engine.cycle({ force: true });
        }
      }

      server.fault = () => 'none';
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
