import { afterEach, expect, it } from 'vitest';
import { serve } from '../testing/http-server.ts';
import { createApi, settle, withTimeout } from './client.ts';
import { sendFile } from '../sync/files.ts';

const open: { close(): void }[] = [];
afterEach(() => open.splice(0).forEach((s) => s.close()));

async function api(...onRequest: Parameters<typeof serve>) {
  const server = await serve(...onRequest);
  open.push(server);
  return createApi(withTimeout(fetch, { quiet: 400, visiting: 5000, sending: 5000 }), server.url);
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
    }, 100);
  });
  expect(await settle(client.GET('/api/v1/me'))).toEqual({ ok: true, data: { id: 'u1', username: 'dan' } });
});

it('gives the server time to visit a slow site when following a feed', async () => {
  const client = await api((_, res) => void setTimeout(() => res.writeHead(200, { 'content-type': 'application/json' }).end('[]'), 700));
  const found = await settle(client.POST('/api/v1/subscriptions/discover', { body: { url: 'https://slow.test' } }));
  expect(found).toEqual({ ok: true, data: [] });
});

it('gives the server time to sign in to a slow mailbox', async () => {
  const client = await api((_, res) => void setTimeout(() => res.writeHead(200, { 'content-type': 'application/json' }).end('{"state":"checking"}'), 700));
  const body = { host: 'imap.slow.test', port: 993, username: 'a', password: 'b' };
  expect((await settle(client.PUT('/api/v1/mailbox', { body }))).ok).toBe(true);
});

it('sends a file as it is, and gives the server time to read it', async () => {
  let got: { url?: string; type?: string; body: string } | undefined;
  const client = await api((req, res) => {
    let body = '';
    req.setEncoding('latin1').on('data', (chunk) => (body += chunk)).on('end', () => {
      got = { url: req.url, type: req.headers['content-type'], body };
      setTimeout(() => res.writeHead(201, { 'content-type': 'application/json' }).end('{"id":"x"}'), 700);
    });
  });
  const file = new File(['%PDF-\x00\x01{"a":1}'], 'Ü & b.pdf');
  const sent = await sendFile(client, file, { id: 'x', location: 'later', signal: new AbortController().signal });
  expect(sent.ok).toBe(true);
  const url = new URL(got!.url!, 'http://any');
  expect([url.pathname, url.searchParams.get('name'), url.searchParams.get('location')]).toEqual(['/api/v1/documents/x/file', 'Ü & b.pdf', 'later']);
  expect([got!.type, got!.body]).toEqual(['application/octet-stream', '%PDF-\x00\x01{"a":1}']);
});

it('does not replay a private upload at a redirected address', async () => {
  let received = false;
  const other = await serve((_, res) => {
    received = true;
    res.writeHead(201, { 'content-type': 'application/json' }).end('{"id":"x"}');
  });
  open.push(other);
  const client = await api((_, res) => {
    res.writeHead(307, { location: other.url }).end();
  });
  const file = new File(['a private document'], 'paper.pdf');
  const result = await sendFile(client, file, { id: 'x', location: 'later', signal: new AbortController().signal });
  expect(received).toBe(false);
  expect(result).toMatchObject({ ok: false, failure: { status: 'network' } });
});

it('falls back to plain text when a proxy sends an object as its error message', async () => {
  const client = await api((_, res) => {
    res.writeHead(503, { 'content-type': 'application/json' }).end('{"error":{"code":"internal","message":{}}}');
  });
  expect(await settle(client.GET('/api/v1/me'))).toMatchObject({ ok: false, failure: { status: 503, message: 'The server answered 503.' } });
});
