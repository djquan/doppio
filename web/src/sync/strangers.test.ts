import { afterEach, describe, expect, it } from 'vitest';
import { createApi, settle, USER } from '../api/client.ts';
import type { User } from '../api/types.ts';
import { makeDoc } from '../testing/factories.ts';
import { serve } from '../testing/http-server.ts';
import { ensureContent } from './content.ts';
import { newClient, replicaSnapshot, type Client } from './testing/harness.ts';
import { SimServer } from './testing/sim-server.ts';

const clients: Client[] = [];
afterEach(async () => {
  while (clients.length) await clients.pop()!.close();
});

const page = '<!doctype html><title>Sign in to WiFi</title>';
const strangers: [string, () => Response][] = [
  ['a 404 page', () => new Response('404 page not found\n', { status: 404 })],
  ['a 403 page', () => new Response(page, { status: 403, headers: { 'content-type': 'text/html' } })],
  ['a 401 that is not from Doppio', () => new Response('Unauthorized', { status: 401 })],
  ['a 410 page', () => new Response('Gone', { status: 410 })],
  ['a 413 page', () => new Response(page, { status: 413 })],
  ['a 502 page', () => new Response('Bad Gateway', { status: 502 })],
  ['another service, in JSON', () => Response.json({ error: 'no route' }, { status: 404 })],
  ['a 200 page', () => new Response(page, { status: 200, headers: { 'content-type': 'text/html' } })],
  ['a 200 in JSON', () => Response.json({ portal: true })],
  ['a 200 with nothing in it', () => new Response('', { status: 200 })],
  ['a 204', () => new Response(null, { status: 204 })],
];

describe.each(strangers)('%s from something between the phone and Doppio', (_, answer) => {
  it('is no answer: everything waiting is kept, nothing is removed, and it arrives later', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    server.external.follow('s1', 'https://f.test/1');
    let between = false;
    const real = server.fetch;
    server.fetch = (...a) => (between ? Promise.resolve(answer()) : real(...a));
    const c = await newClient(server);
    clients.push(c);
    await c.engine.cycle({ force: true });

    between = true;
    const highlight = await c.m.createHighlight({ documentId: 'd1', quote: 'q', anchor: null, color: 'pink', note: 'a long thought' });
    await c.m.moveDocument('d1', 'later');
    await c.m.editSubscription('s1', { folder: 'News' });
    for (let i = 0; i < 3; i++) await c.engine.cycle({ force: true });
    expect(c.engine.status.get()).toMatchObject({ phase: 'offline', pending: 3 });
    expect(await c.r.db.get('documents', 'd1')).toMatchObject({ location: 'later' });
    expect(await c.r.db.get('highlights', highlight)).toMatchObject({ note: 'a long thought' });
    expect(c.notices).toEqual([]);

    between = false;
    await c.engine.cycle({ force: true });
    expect(server.highlights.get(highlight)!.value.note).toBe('a long thought');
    expect(server.subscriptions.get('s1')!.value.folder).toBe('News');
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  });

  it('does not end a pull, an article body or the question who is signed in', async () => {
    const server = new SimServer();
    server.external.saveDocument('d1', 'https://a.test/1');
    const c = await newClient(server);
    clients.push(c);
    await c.engine.cycle({ force: true });
    const cursor = await c.r.db.get('meta', 'cursor');
    server.fetch = async () => answer();
    await c.engine.cycle({ force: true });
    expect(c.engine.status.get().phase).toBe('offline');
    expect(await c.r.db.get('meta', 'cursor')).toBe(cursor);
    expect(await c.r.db.count('documents')).toBe(1);
    expect(await ensureContent(c.r, c.engine.api, makeDoc())).toBe('offline');
    const me = await settle<User>(createApi(async () => answer(), 'http://doppio.test').GET('/api/v1/me'), USER);
    expect(me).toMatchObject({ ok: false, failure: { status: 'network' } });
  });
});

it('over real HTTP, a proxy that answers for a stopped server costs nothing', async () => {
  const proxy = await serve((_, res) => void res.writeHead(404, { 'content-type': 'text/plain' }).end('404 page not found\n'));
  const me = await settle<User>(createApi(fetch, proxy.url).GET('/api/v1/me'), USER);
  expect(me).toMatchObject({ ok: false, failure: { status: 'network' } });
  proxy.close();
});

it('waits as long as a proxy asks', async () => {
  const busy = async () => new Response('busy', { status: 503, headers: { 'retry-after': '30' } });
  const me = await settle<User>(createApi(busy, 'http://doppio.test').GET('/api/v1/me'), USER);
  expect(me).toMatchObject({ ok: false, failure: { status: 'network', retryAfterMs: 30_000 } });
});
