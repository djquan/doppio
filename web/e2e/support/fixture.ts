import { createReadStream, existsSync, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join, resolve } from 'node:path';
import { buildLibrary, type Library } from './library.ts';

const dist = resolve(import.meta.dirname, '../../dist');
const types: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png',
  '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.json': 'application/json',
};

const USER = { id: '01900000-0000-7000-8000-0000000000aa', username: 'dan', is_admin: true };

const body = (req: IncomingMessage) => new Promise<Buffer>((ok) => {
  const parts: Buffer[] = [];
  req.on('data', (c) => parts.push(c));
  req.on('end', () => ok(Buffer.concat(parts)));
});

export interface Fixture {
  url: string;
  library: Library;
  stop(): Promise<void>;
}

/**
 * A real HTTP server that speaks the sync part of the contract from an in-memory library, and
 * serves the built app. It exists for the screenshot run, because the real server cannot fetch
 * pages yet and so cannot take saved documents.
 */
export async function startFixture(): Promise<Fixture> {
  const library = buildLibrary();
  const send = (res: ServerResponse, status: number, data?: unknown, headers: Record<string, string> = {}) => {
    res.writeHead(status, data === undefined ? headers : { 'content-type': 'application/json', ...headers });
    res.end(data === undefined ? undefined : JSON.stringify(data));
  };

  const server: Server = createServer(async (req, res) => {
    const url = new URL(req.url!, 'http://x');
    if (url.pathname.startsWith('/api/v1/')) {
      const path = url.pathname.slice('/api/v1'.length);
      const signedIn = /doppio_session=ok/.test(req.headers.cookie ?? '');
      if (path === '/status') return send(res, 200, { version: 'fixture', setup_required: false });
      if (path === '/session' && req.method === 'POST') return send(res, 200, USER, { 'set-cookie': 'doppio_session=ok; Path=/; HttpOnly' });
      if (!signedIn) return send(res, 401, { error: { code: 'unauthorized', message: 'sign in' } });
      if (path === '/session' && req.method === 'DELETE') return send(res, 204, undefined, { 'set-cookie': 'doppio_session=; Path=/; Max-Age=0' });
      if (path === '/me') return send(res, 200, USER);
      if (path === '/tokens') return send(res, 200, req.method === 'GET' ? [] : {});
      const content = path.match(/^\/documents\/([^/]+)\/content$/);
      if (content) {
        const c = library.contents.get(content[1]!);
        return c ? send(res, 200, { content_id: c.content_id, document_id: content[1], html: c.html }) : send(res, 404, { error: { code: 'not_found', message: 'no' } });
      }
      const raw = await body(req);
      const init: RequestInit = { method: req.method, headers: { 'content-type': 'application/json' }, body: raw.length ? new Uint8Array(raw) : undefined };
      const out = await library.sim.fetch(new Request(`http://x${url.pathname}${url.search}`, init));
      res.writeHead(out.status, { 'content-type': out.headers.get('content-type') ?? 'application/json' });
      res.end(Buffer.from(await out.arrayBuffer()));
      return;
    }
    let file = join(dist, decodeURIComponent(url.pathname));
    if (!file.startsWith(dist) || !existsSync(file) || statSync(file).isDirectory()) file = join(dist, 'index.html');
    res.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' });
    createReadStream(file).pipe(res);
  });

  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  const { port } = server.address() as AddressInfo;
  return { url: `http://127.0.0.1:${port}`, library, stop: () => new Promise((ok) => server.close(() => ok())) };
}
