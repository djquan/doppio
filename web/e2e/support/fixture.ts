import { createReadStream, existsSync, readFileSync, statSync } from 'node:fs';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { extname, join, resolve } from 'node:path';
import { buildLibrary, changeDocument, samsLibrary, type Library } from './library.ts';

const dist = resolve(import.meta.dirname, '../../dist');
const types: Record<string, string> = {
  '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png',
  '.woff2': 'font/woff2', '.webmanifest': 'application/manifest+json', '.json': 'application/json',
};

const person = (n: number, username: string, library: Library) => ({
  user: { id: `01900000-0000-7000-8000-0000000000${n}`, username, is_admin: n === 10 },
  library,
});

const body = (req: IncomingMessage) => new Promise<Buffer>((ok) => {
  const parts: Buffer[] = [];
  req.on('data', (c) => parts.push(c));
  req.on('end', () => ok(Buffer.concat(parts)));
});

/** A photo to look at in screenshots: a sky, a sun and some hills. */
const draw = (w: number, h: number, hue: number) => `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 100 100" preserveAspectRatio="none">
<defs><linearGradient id="g" x2="0" y2="1"><stop stop-color="hsl(${hue} 45% 62%)"/><stop offset="1" stop-color="hsl(${(hue + 40) % 360} 60% 82%)"/></linearGradient></defs>
<path fill="url(#g)" d="M0 0h100v100H0z"/><ellipse cx="68" cy="34" rx="${(900 / w) * 10}" ry="${(900 / h) * 10}" fill="#fff" opacity=".85"/>
<path fill="hsl(${hue} 30% 38%)" d="M0 70 22 50l16 14 20-24 24 30 18-12v42H0z"/><path fill="hsl(${hue} 35% 22%)" d="M0 84 30 70l28 12 22-10 20 8v20H0z"/></svg>`;

export interface Fixture {
  url: string;
  /** What dan and sam each have on the server. */
  library: Library;
  sams: Library;
  /** `hang` accepts every connection and answers nothing. `proxy` answers the API with a proxy's 502 page. */
  mode: 'ok' | 'hang' | 'proxy';
  /** What article images get: the image, a cut connection, or a page from a proxy. */
  images: 'ok' | 'cut' | 'page';
  /** An image sends its first bytes and then the rest once this is done, as over a slow connection. */
  imagesHeld: Promise<void> | null;
  /** Assets that are no longer there, as after an update. */
  gone: RegExp | null;
  /** How often the page itself was loaded. */
  loads: number;
  /** Close the port, as when the server is stopped. */
  down(): Promise<void>;
  up(): Promise<void>;
  stop(): Promise<void>;
}

/**
 * A real HTTP server that speaks the sync part of the contract from an in-memory library, and
 * serves the built app. Unlike the real binary it can hang, stop and come back, and hold a page
 * that is still being fetched or has failed.
 */
export async function startFixture(): Promise<Fixture> {
  const people = new Map([
    ['dan', person(10, 'dan', buildLibrary())],
    ['sam', person(11, 'sam', samsLibrary())],
  ]);
  const send = (res: ServerResponse, status: number, data?: unknown, headers: Record<string, string> = {}) => {
    res.writeHead(status, data === undefined ? headers : { 'content-type': 'application/json', ...headers });
    res.end(data === undefined ? undefined : JSON.stringify(data));
  };

  const server: Server = createServer(async (req, res) => {
    if (fixture.mode === 'hang') return;
    const url = new URL(req.url!, 'http://x');
    if (url.pathname.startsWith('/api/v1/')) {
      if (fixture.mode === 'proxy') return void res.writeHead(502, { 'content-type': 'text/html' }).end('<h1>Bad Gateway</h1>');
      const path = url.pathname.slice('/api/v1'.length);
      const who = people.get(/doppio_session=(\w+)/.exec(req.headers.cookie ?? '')?.[1] ?? '');
      if (path === '/status') return send(res, 200, { version: 'fixture', setup_required: false });
      const raw = await body(req);
      if (path === '/session' && req.method === 'POST') {
        const asked = people.get(JSON.parse(raw.toString()).username);
        if (!asked) return send(res, 401, { error: { code: 'unauthorized', message: 'no' } });
        return send(res, 200, asked.user, { 'set-cookie': `doppio_session=${asked.user.username}; Path=/; HttpOnly` });
      }
      if (!who) return send(res, 401, { error: { code: 'unauthorized', message: 'sign in' } });
      if (path === '/session' && req.method === 'DELETE') return send(res, 204, undefined, { 'set-cookie': 'doppio_session=; Path=/; Max-Age=0' });
      if (path === '/me') return send(res, 200, who.user);
      if (path === '/tokens') return send(res, 200, req.method === 'GET' ? [] : {});
      if (path.startsWith('/images/')) {
        if (fixture.images === 'cut') return void res.destroy();
        if (fixture.images === 'page') return void res.writeHead(200, { 'content-type': 'text/html' }).end('<h1>Sign in to WiFi</h1>');
        const drawn = /^\/images\/drawn\/(\d+)x(\d+)-(\d+)$/.exec(path);
        if (drawn) return void res.writeHead(200, { 'content-type': 'image/svg+xml' }).end(draw(+drawn[1]!, +drawn[2]!, +drawn[3]!));
        const png = readFileSync(join(dist, 'icon-180.png'));
        res.writeHead(200, { 'content-type': 'image/png' }).write(png.subarray(0, 1000));
        await fixture.imagesHeld;
        return void res.end(png.subarray(1000));
      }
      const { sim, contents } = who.library;
      const [, id, verb] = path.match(/^\/documents\/([^/]+)\/(content|refetch)$/) ?? [];
      if (verb === 'content') {
        const c = contents.get(id!);
        return c ? send(res, 200, { content_id: c.content_id, document_id: id, html: c.html }) : send(res, 404, { error: { code: 'not_found', message: 'no' } });
      }
      if (verb === 'refetch') {
        sim.requests.push(`POST ${path}`);
        return send(res, 202, changeDocument(who.library, id!, { content_state: 'pending' }));
      }
      const init: RequestInit = { method: req.method, headers: { 'content-type': 'application/json' }, body: raw.length ? new Uint8Array(raw) : undefined };
      sim.now = Date.now();
      const out = await sim.fetch(new Request(`http://x${url.pathname}${url.search}`, init));
      res.writeHead(out.status, { 'content-type': out.headers.get('content-type') ?? 'application/json' });
      res.end(Buffer.from(await out.arrayBuffer()));
      return;
    }
    if (fixture.gone?.test(url.pathname)) return void res.writeHead(404).end();
    if (url.pathname === '/') fixture.loads += 1;
    let file = join(dist, decodeURIComponent(url.pathname));
    if (!file.startsWith(dist) || !existsSync(file) || statSync(file).isDirectory()) file = join(dist, 'index.html');
    res.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' });
    createReadStream(file).pipe(res);
  });

  const listen = (port: number) => new Promise<void>((ok) => server.listen(port, '127.0.0.1', ok));
  await listen(0);
  const { port } = server.address() as AddressInfo;
  const down = () =>
    new Promise<void>((ok) => {
      server.close(() => ok());
      server.closeAllConnections();
    });
  const fixture: Fixture = {
    url: `http://127.0.0.1:${port}`,
    library: people.get('dan')!.library,
    sams: people.get('sam')!.library,
    mode: 'ok',
    images: 'ok',
    imagesHeld: null,
    gone: null,
    loads: 0,
    down,
    up: () => listen(port),
    stop: down,
  };
  return fixture;
}
