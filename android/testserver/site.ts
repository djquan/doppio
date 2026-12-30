import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { crc32, deflateSync } from 'node:zlib';
import type { Document, Subscription } from '../../web/src/api/types.ts';
import { buildLibrary } from '../../web/e2e/support/library.ts';
import { addMagazine } from '../../web/e2e/support/magazine.ts';
import { publications, storyFeed } from '../../web/e2e/support/stories.ts';

const library = buildLibrary();
addMagazine(library);
const documents = [...library.sim.documents.values()].map((d) => d.value);

/** The feeds and articles of the web app's test library, as real pages for Doppio to fetch. */
export interface Site {
  url: string;
  saved: { url: string; title: string; location: Document['location']; tags: string[]; quotes: string[] }[];
  feeds: { url: string; folder: string | null }[];
}

const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');

function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  const [size, check] = [Buffer.alloc(4), Buffer.alloc(4)];
  size.writeUInt32BE(data.length);
  check.writeUInt32BE(crc32(body));
  return Buffer.concat([size, body, check]);
}

/** A soft diagonal of one color, so that a missing picture is easy to tell from a drawn one. */
function png(width: number, height: number, hue: number): Buffer {
  const channel = (offset: number, light: number) => light - 0.25 * Math.max(-1, Math.min(1, Math.min(((offset + hue / 30) % 12) - 3, 9 - ((offset + hue / 30) % 12))));
  const rows = Buffer.alloc(height * (1 + width * 3));
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const light = 0.45 + 0.3 * ((x / width + y / height) / 2);
      const at = y * (1 + width * 3) + 1 + x * 3;
      [0, 8, 4].forEach((offset, i) => (rows[at + i] = Math.round(255 * channel(offset, light))));
    }
  }
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', head), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}

const drawn = (path: string) => path.replace(/\/api\/v1\/images\/drawn\/([\w-]+)/g, '/drawn/$1.png');

const long = Array.from({ length: 120 }, (_, i) => `<p>Paragraph ${i + 1} of a long article. It is here so that a reader has a place to keep, with café, naïve, \u{1F9ED} and 日本語 in it, and enough words that it runs over more than one line on every screen.</p>`).join('\n');

export async function startSite(): Promise<Site> {
  let base = '';
  const page = (title: string, site: string, html: string, author?: string | null, image?: string | null) =>
    `<!doctype html><html><head><title>${escape(title)}</title><meta property="og:site_name" content="${escape(site)}">
${author ? `<meta name="author" content="${escape(author)}">` : ''}${image ? `<meta property="og:image" content="${base}${drawn(image)}">` : ''}
</head><body><article><h1>${escape(title)}</h1>${drawn(html)}</article></body></html>`;
  const feedOf = (sub: Subscription) => documents.filter((d) => d.subscription_id === sub.id);
  const item = (d: Document) => `<item><title>${escape(d.title)}</title><link>${base}/p/${d.id}</link><guid>${base}/p/${d.id}</guid><pubDate>${new Date(d.sort_at).toUTCString()}</pubDate><author>${escape(d.author ?? '')}</author><description>${escape(d.excerpt)}</description></item>`;
  const subs = [...library.sim.subscriptions.values()].map((s) => s.value).filter((s) => !s.problem);

  const server: Server = createServer((req, res) => {
    const [, kind, name] = req.url!.split('/');
    const send = (type: string, body: string | Buffer, status = 200) => void res.writeHead(status, { 'content-type': type }).end(body);
    const picture = name?.match(/^(\d+)x(\d+)-(\d+)\.png$/);
    const doc = documents.find((d) => d.id === name);
    const sub = subs.find((s) => `${s.id}.xml` === name);
    if (kind === 'drawn' && picture) return send('image/png', png(+picture[1]! / 4, +picture[2]! / 4, +picture[3]!));
    if (kind === 'p' && doc) return send('text/html; charset=utf-8', page(doc.title, doc.site_name ?? '', library.contents.get(doc.id)!.html, doc.author, doc.image_url));
    if (kind === 'coast') return send('text/html; charset=utf-8', page('Evening coast', 'Harbor', [
      '<p>We waited in the harbor as the light began to fade and the tide turned.</p>',
      '<img src="/drawn/720x360-26.png" alt="Cliffs">',
      '<img src="/drawn/768x384-41.png" alt="Boats">',
      '<p>After the last boat disappeared, we walked back along the wall. The fishermen were stowing their ropes away on deck. A heron stood still in the shallows, looking into the last pools of water.</p>',
      '<p>From the top of the hill the morning path was visible across the whole headland. We packed our bags for the walk back to town and took one final look at the sea.</p>',
    ].join('')));
    if (kind === 'long') return send('text/html; charset=utf-8', page('A long article', 'Long Reads', long));
    if (kind === 'story' && name && publications.includes(name)) return send('application/rss+xml', storyFeed(base, name));
    if (kind === 'feed' && sub) {
      return send('application/rss+xml', `<?xml version="1.0"?><rss version="2.0"><channel><title>${escape(sub.title)}</title><link>${base}/home/${sub.id}</link>${feedOf(sub).map(item).join('')}</channel></rss>`);
    }
    if (kind === 'home') return send('text/html', `<!doctype html><title>Home</title><link rel="alternate" type="application/rss+xml" title="Atom" href="/feed/${name}.xml"><p>Home</p>`);
    send('text/plain', 'no such page', 404);
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  const quotes = (id: string) => [...library.sim.highlights.values()].filter((h) => h.value.document_id === id).map((h) => h.value.quote);
  return {
    url: base,
    saved: documents.filter((d) => d.location !== 'feed').map((d) => ({ url: `${base}/p/${d.id}`, title: d.title, location: d.location, tags: d.tags, quotes: quotes(d.id) })),
    feeds: subs.map((s) => ({ url: `${base}/feed/${s.id}.xml`, folder: s.folder })),
  };
}
