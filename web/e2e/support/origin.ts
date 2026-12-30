import { createServer, type Server } from 'node:http';
import { readFileSync } from 'node:fs';
import type { AddressInfo } from 'node:net';

export interface Origin {
  url: string;
  publishImage(path: string): void;
  publishFeed(path: string, xml: string): void;
  stop(): Promise<void>;
}

const article = `<!doctype html><html><head><title>Origin article</title></head><body><article>
<h1>Origin article</h1>
<p>The quick brown fox jumps over the lazy dog, and the dog does not mind at all.</p>
<p>A second paragraph, so that there is something to scroll past and something to keep.</p>
</article></body></html>`;

/** Real sites nest their paragraphs, as Wikipedia does. */
const nested = `<!doctype html><html><head><title>Nested article</title></head><body><article><h1>Nested article</h1>
<div class="content"><div class="parser">
${['First', 'Second', 'Third'].map((n) => `<p>${n} paragraph, long enough that a reader keeps it, with a comma, and with a few more words so that it scores like prose does.</p>`).join('\n')}
</div></div></article></body></html>`;

/** A small real HTTP site: one article and one feed that points at it. */
export async function startOrigin(): Promise<Origin> {
  let base = '';
  const images = new Set<string>();
  const feeds = new Map<string, string>();
  const server: Server = createServer((req, res) => {
    if (req.url && feeds.has(req.url)) {
      res.writeHead(200, { 'content-type': 'application/rss+xml' });
      res.end(feeds.get(req.url));
    } else if (req.url && images.has(req.url)) {
      res.writeHead(200, { 'content-type': 'image/png' });
      res.end(readFileSync(new URL('../../public/icon-180.png', import.meta.url)));
    } else if (req.url?.endsWith('.png')) {
      res.writeHead(404).end();
    } else if (req.url === '/feed.xml') {
      res.writeHead(200, { 'content-type': 'application/rss+xml' });
      res.end(`<?xml version="1.0"?><rss version="2.0"><channel><title>Origin feed</title><link>${base}/</link>
<item><title>Origin article</title><link>${base}/post</link><guid>${base}/post</guid><pubDate>Mon, 21 Dec 2026 10:00:00 GMT</pubDate><description>The quick brown fox.</description></item>
</channel></rss>`);
    } else if (req.url === '/post') {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end(article);
    } else if (req.url === '/nested') {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end(nested);
    } else {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end(`<!doctype html><html><head><title>Origin</title><link rel="alternate" type="application/rss+xml" title="Atom" href="/feed.xml"></head><body><p>Home</p></body></html>`);
    }
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  return {
    url: base,
    publishImage: (path) => images.add(path),
    publishFeed: (path, xml) => feeds.set(path, xml),
    stop: () => new Promise((ok) => server.close(() => ok())),
  };
}
