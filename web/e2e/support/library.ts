import { JSDOM } from 'jsdom';
import type { Document, Highlight, Subscription } from '../../src/api/types.ts';
import { ARTICLES } from './articles.ts';
import { SimServer } from '../../src/sync/testing/sim-server.ts';

/** The text a browser gets from `textContent`, which is what anchors count into. */
export function canonicalText(html: string): string {
  return new JSDOM(`<div id="x">${html}</div>`).window.document.getElementById('x')!.textContent!;
}

const HOUR = 3_600_000;

const FEEDS: { title: string; folder: string | null; site: string; items: { title: string; excerpt: string; author: string; words: number }[] }[] = [
  {
    title: 'Slow Reader Weekly',
    folder: 'Reading',
    site: 'https://slowreader.example.org',
    items: [
      { title: 'What a commonplace book gets right', excerpt: 'Copying out a passage by hand slows you down just enough to notice why you liked it.', author: 'Ines Okafor', words: 1450 },
      { title: 'The case against the unread count', excerpt: 'A number that only goes up is not information, it is pressure.', author: 'Ines Okafor', words: 820 },
      { title: 'Notes on a year of paper', excerpt: 'I went back to paper for twelve months. Here is what stuck and what did not.', author: 'Mateus Lind', words: 2300 },
    ],
  },
  {
    title: 'Bench Notes',
    folder: 'Making',
    site: 'https://benchnotes.example.net',
    items: [
      { title: 'A better way to cut a dovetail', excerpt: 'Mark once, cut to the line, and stop correcting a joint that is already fine.', author: 'Priya Natarajan', words: 1100 },
      { title: 'Why my shop smells like linseed', excerpt: 'An honest accounting of finishes, with the ones I would not use again.', author: 'Priya Natarajan', words: 960 },
    ],
  },
  {
    title: 'The Long Pour',
    folder: null,
    site: 'https://longpour.example.com',
    items: [
      { title: 'Water is an ingredient', excerpt: 'Most of a cup is water, and most advice about coffee ignores that.', author: 'Cal Brandt', words: 1800 },
    ],
  },
];

export interface Library {
  sim: SimServer;
  contents: Map<string, { content_id: number; html: string }>;
  ids: { first: string; margins: string; shot: string };
}

/** Builds a library in a SimServer the way a person's sync would deliver it. */
export function buildLibrary(): Library {
  const sim = new SimServer();
  const now = Date.now();
  sim.now = now;
  const contents: Library['contents'] = new Map();
  let n = 0;
  const id = () => `01900000-0000-7000-8000-${String(++n).padStart(12, '0')}`;
  const put = <T>(map: Map<string, { value: T; rev: number; clocks: Record<string, number> }>, key: string, value: T) => {
    map.set(key, { value, rev: ++sim.rev, clocks: {} });
  };

  const ids = { first: '', margins: '', shot: '' };
  ARTICLES.forEach((a, i) => {
    const docId = id();
    if (i === 0) ids.first = docId;
    if (a.url.includes('double-shot')) ids.shot = docId;
    if (a.url.includes('marginalia')) ids.margins = docId;
    const text = canonicalText(a.html);
    contents.set(docId, { content_id: 1, html: a.html });
    const host = new URL(a.url).host;
    const doc: Document = {
      id: docId, kind: 'article', source: 'saved', subscription_id: null, url: a.url, title: a.title,
      author: null, site_name: host, image_url: null, excerpt: text.slice(0, 140), word_count: text.split(/\s+/).length,
      published_at: now - (i + 2) * 24 * HOUR, content_id: 1, content_state: 'ready', location: a.location,
      seen: a.location === 'archive', progress: 0, tags: a.tags ?? [], sort_at: now - i * 3 * HOUR,
    };
    put(sim.documents, docId, doc);
    for (const h of a.highlights ?? []) {
      const start = text.indexOf(h.quote);
      if (start < 0) throw new Error(`quote not found in ${a.title}: ${h.quote}`);
      const end = start + h.quote.length;
      const hl: Highlight = {
        id: id(), document_id: docId, source: 'doppio', quote: h.quote, note: h.note ?? '', color: h.color, tags: h.tags ?? [],
        anchor: { content_id: 1, start, end, prefix: text.slice(Math.max(0, start - 32), start), suffix: text.slice(end, end + 32) },
        position: null, highlighted_at: now - (ARTICLES.length - i) * HOUR + n * 1000, reviewed_at: null,
      };
      put(sim.highlights, hl.id, hl);
    }
  });

  FEEDS.forEach((f, fi) => {
    const sub: Subscription = { id: id(), kind: 'feed', feed_url: `${f.site}/feed.xml`, site_url: f.site, title: f.title, folder: f.folder, problem: null, created_at: now - 30 * 24 * HOUR };
    put(sim.subscriptions, sub.id, sub);
    f.items.forEach((it, k) => {
      const docId = id();
      const html = `<p>${it.excerpt}</p><p>The rest of this piece is not part of the screenshot library.</p>`;
      contents.set(docId, { content_id: 1, html });
      put(sim.documents, docId, {
        id: docId, kind: 'article', source: 'feed', subscription_id: sub.id, url: `${f.site}/p/${k}`, title: it.title, author: it.author,
        site_name: new URL(f.site).host, image_url: null, excerpt: it.excerpt, word_count: it.words,
        published_at: now - (fi * 5 + k * 9 + 3) * HOUR, content_id: 1, content_state: 'ready', location: 'feed', seen: k === 2 && fi === 0,
        progress: 0, tags: [], sort_at: now - (fi * 5 + k * 9 + 3) * HOUR,
      } satisfies Document);
    });
  });
  const broken = { id: id(), kind: 'feed', feed_url: 'https://gone.example.org/rss', site_url: null, title: 'Gone Fishing', folder: null, problem: 'The feed address answered 404 three times in a row.', created_at: now - 60 * 24 * HOUR } satisfies Subscription;
  put(sim.subscriptions, broken.id, broken);
  return { sim, contents, ids };
}

/** More unseen articles in a feed, each older than everything that is there. */
export function addFeedItems(library: Library, feed: string, count: number): void {
  const { sim, contents } = library;
  const sub = [...sim.subscriptions.values()].find((s) => s.value.title === feed)!.value;
  const like = [...sim.documents.values()].find((d) => d.value.subscription_id === sub.id)!.value;
  for (let i = 1; i <= count; i++) {
    const id = `01900000-0000-7000-8000-1${String(i).padStart(11, '0')}`;
    contents.set(id, { content_id: 1, html: `<p>Text of number ${i}.</p>` });
    const value: Document = { ...like, id, url: `${sub.site_url}/more/${i}`, title: `Number ${i}`, sort_at: like.sort_at - (100 + i) * HOUR };
    sim.documents.set(id, { value, rev: ++sim.rev, clocks: {} });
  }
}

/** One saved article that only sam has. */
export function samsLibrary(): Library {
  const sim = new SimServer();
  sim.now = Date.now();
  const id = '01900000-0000-7000-8000-00000000aaaa';
  sim.external.saveDocument(id, 'https://sam.example.org/only-sam');
  const library: Library = { sim, contents: new Map(), ids: { first: id, margins: id, shot: id } };
  changeDocument(library, id, { title: 'An article only sam has' });
  return library;
}

/** Change a document on the server, as its own background work would. */
export function changeDocument({ sim }: Library, id: string, patch: Partial<Document>): Document {
  const row = sim.documents.get(id)!;
  row.value = { ...row.value, ...patch };
  row.rev = ++sim.rev;
  return row.value;
}
