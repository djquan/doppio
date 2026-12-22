import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';

export interface Origin {
  url: string;
  stop(): Promise<void>;
}

const article = `<!doctype html><html><head><title>Origin article</title></head><body><article>
<h1>Origin article</h1>
<p>The quick brown fox jumps over the lazy dog, and the dog does not mind at all.</p>
<p>A second paragraph, so that there is something to scroll past and something to keep.</p>
</article></body></html>`;

/** A small real HTTP site: one article and one feed that points at it. */
export async function startOrigin(): Promise<Origin> {
  let base = '';
  const server: Server = createServer((req, res) => {
    if (req.url === '/feed.xml') {
      res.writeHead(200, { 'content-type': 'application/rss+xml' });
      res.end(`<?xml version="1.0"?><rss version="2.0"><channel><title>Origin feed</title><link>${base}/</link>
<item><title>Origin article</title><link>${base}/post</link><guid>${base}/post</guid><pubDate>Mon, 21 Dec 2026 10:00:00 GMT</pubDate><description>The quick brown fox.</description></item>
</channel></rss>`);
    } else if (req.url === '/post') {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end(article);
    } else {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end(`<!doctype html><html><head><title>Origin</title><link rel="alternate" type="application/rss+xml" href="/feed.xml"></head><body><p>Home</p></body></html>`);
    }
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  return { url: base, stop: () => new Promise((ok) => server.close(() => ok())) };
}
