import { afterEach, expect, it } from 'vitest';
import { serve } from '../testing/http-server.ts';
import { createApi, settle, withTimeout } from './client.ts';

const open: { close(): void }[] = [];
afterEach(() => open.splice(0).forEach((s) => s.close()));

async function api(...onRequest: Parameters<typeof serve>) {
  const server = await serve(...onRequest);
  open.push(server);
  return createApi(withTimeout(fetch, { quiet: 150, visiting: 600 }), server.url);
}

it('counts a server that accepts and never answers as offline', async () => {
  const client = await api(() => {});
  expect(await settle(client.GET('/api/v1/me'))).toMatchObject({ ok: false, failure: { status: 'network' } });
});

it('counts an answer that stops halfway as offline', async () => {
  const client = await api((_, res) => {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.write('{"id":');
  });
  expect(await settle(client.GET('/api/v1/me'))).toMatchObject({ ok: false, failure: { status: 'network' } });
});

it('waits for a slow answer that keeps arriving', async () => {
  const client = await api((_, res) => {
    res.writeHead(200, { 'content-type': 'application/json' });
    const parts = ['{"id"', ':"u1"', ',"user', 'name"', ':"dan', '"}'];
    const timer = setInterval(() => {
      const next = parts.shift();
      if (next) return void res.write(next);
      clearInterval(timer);
      res.end();
    }, 60);
  });
  expect(await settle(client.GET('/api/v1/me'))).toEqual({ ok: true, data: { id: 'u1', username: 'dan' } });
});

it('gives the server time to visit a slow site when following a feed', async () => {
  const client = await api((_, res) => void setTimeout(() => res.writeHead(200, { 'content-type': 'application/json' }).end('[]'), 300));
  const found = await settle(client.POST('/api/v1/subscriptions/discover', { body: { url: 'https://slow.test' } }));
  expect(found).toEqual({ ok: true, data: [] });
});

it('gives the server time to sign in to a slow mailbox', async () => {
  const client = await api((_, res) => void setTimeout(() => res.writeHead(200, { 'content-type': 'application/json' }).end('{"state":"checking"}'), 300));
  const body = { host: 'imap.slow.test', port: 993, username: 'a', password: 'b' };
  expect((await settle(client.PUT('/api/v1/mailbox', { body }))).ok).toBe(true);
});
