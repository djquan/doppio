import { describe, expect, it } from 'vitest';
import { createApi } from '../api/client.ts';
import { deleteReplica } from '../replica/db.ts';
import { closeReplica, openUserReplica } from '../replica/replica.ts';
import { ensureContent, ensurePages, imagesIn, planContent, syncContent } from './content.ts';
import { createMutations } from './mutations.ts';
import { makeDoc } from '../testing/factories.ts';
import { serve } from '../testing/http-server.ts';
import { countIdb } from '../testing/idb-count.ts';

const doc = makeDoc;

describe('planContent', () => {
  const wanted = Array.from({ length: 3 }, (_, i) => doc({ id: `w${i}`, content_id: 1 }));
  it('fetches what is missing or out of date, up to the budget', () => {
    const plan = planContent({ wanted, cached: new Map([['w0', 1], ['w1', 0]]), protectedIds: new Set() });
    expect(plan.fetch).toEqual(['w1', 'w2']);
  });
  it('evicts what fell out of the budget but never what has a pending highlight', () => {
    const plan = planContent({
      wanted,
      cached: new Map([['w0', 1], ['w4', 1], ['old1', 1], ['old2', 1]]),
      protectedIds: new Set(['old2', 'w4']),
    });
    expect(plan.evict.sort()).toEqual(['old1']);
  });
});

describe('imagesIn', () => {
  it('finds proxied images once each, and ignores the rest', () => {
    const html = '<p><img src="/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&amp;y=2" alt=""><img src="/api/v1/images/sig/b"><img src="/api/v1/images/sig/b"><img src="https://evil/c.png"></p>';
    expect(imagesIn(html)).toEqual(['/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&y=2', '/api/v1/images/sig/b']);
  });
});

describe('the bodies on this device', () => {
  it('never displays or stores text or PDF pages that belong to a different document', async () => {
    const r = await openUserReplica(crypto.randomUUID());
    const pdf = doc({ kind: 'pdf' });
    await r.db.put('documents', pdf);
    const server = await serve((_, res) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: 'other', content_id: pdf.content_id, html: 'other text', pages: [] }));
    });
    try {
      const api = createApi(fetch, server.url);
      expect(await ensureContent(r, api, pdf)).toBe('offline');
      expect(await r.db.get('content', pdf.id)).toBeUndefined();
      const body = { document_id: pdf.id, content_id: pdf.content_id, html: 'my text', images: [], opened_at: 42 };
      await r.db.put('content', body);
      expect(await ensurePages(r, api, body)).toBe('offline');
      expect(await r.db.get('content', pdf.id)).toEqual(body);
    } finally {
      server.close();
      closeReplica(r);
      await deleteReplica(r.userId);
    }
  });

  it.each(['deleted', 'updated', 'opened'] as const)('a late download respects a PDF that was %s while it waited', async (action) => {
    const r = await openUserReplica(crypto.randomUUID());
    const pdf = doc({ kind: 'pdf', content_id: 1 });
    await r.db.put('documents', pdf);
    const current = action === 'updated' ? 2 : 1;
    const pages = [{ width: 10, height: 20, image_url: '/page', lines: [] }];
    const server = await serve(async (_, res) => {
      if (action === 'deleted') await r.db.delete('documents', pdf.id);
      else {
        await r.db.put('documents', { ...pdf, content_id: current });
        await r.db.put('content', { document_id: pdf.id, content_id: current, html: 'pdf', pages, images: [], opened_at: 42 });
      }
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: pdf.id, content_id: 1, html: 'pdf' }));
    });
    try {
      await syncContent(r, createApi(fetch, server.url), { budget: 1 });
      const stored = await r.db.get('content', pdf.id);
      if (action === 'deleted') expect(stored).toBeUndefined();
      else expect(stored).toMatchObject({ content_id: current, pages, opened_at: 42 });
    } finally {
      server.close();
      closeReplica(r);
      await deleteReplica(r.userId);
    }
  });

  /** A server that has a body for every document, and a replica that knows `docs`. */
  async function device(docs: ReturnType<typeof doc>[]) {
    const asked: string[] = [];
    const server = await serve((req, res) => {
      const id = /documents\/([^/]+)\/content/.exec(req.url!)![1]!;
      asked.push(id);
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: id, content_id: 1, html: `<p>${id}</p>` }));
    });
    const r = await openUserReplica(crypto.randomUUID());
    for (const d of docs) await r.db.put('documents', d);
    const api = createApi(fetch, server.url);
    const stored = async () => (await r.db.getAllKeys('content')).sort();
    return {
      r,
      asked,
      stored,
      sync: (budget: number) => syncContent(r, api, { budget }),
      open: (d: ReturnType<typeof doc>) => ensureContent(r, api, d),
      async close() {
        server.close();
        closeReplica(r);
        await deleteReplica(r.userId);
      },
    };
  }

  it('stops reading at the offline budget and breaks ties in the same order as the list', async () => {
    const docs = Array.from({ length: 100 }, (_, i) => doc({ id: String(i), location: 'later', sort_at: 42 }));
    const d = await device([...docs, doc({ location: 'inbox' }), doc({ location: 'archive' })]);
    try {
      const { read } = await countIdb(() => d.sync(2));
      expect(await d.stored()).toEqual(['98', '99']);
      expect(read.documents).toBeLessThan(10);
    } finally {
      await d.close();
    }
  });

  it('are read once in a sync that has nothing to download', async () => {
    const docs = Array.from({ length: 30 }, (_, i) => doc({ id: `b${i}` }));
    const d = await device(docs);
    await d.sync(100);
    expect(d.asked.length).toBe(30);
    const { read } = await countIdb(() => d.sync(100));
    expect(read.content).toBe(30);
    expect(d.asked.length).toBe(30);
    await d.close();
  });

  it('make room for newer ones, but not the one that was just opened', async () => {
    const [old, opened] = [doc({ id: 'old', sort_at: 1 }), doc({ id: 'opened', sort_at: 2 })];
    const d = await device([old, opened]);
    await d.sync(2);
    expect(await d.open(opened)).toMatchObject({ html: '<p>opened</p>' });
    for (const id of ['new1', 'new2']) await d.r.db.put('documents', doc({ id, sort_at: 10 }));
    await d.sync(2);
    expect(await d.stored()).toEqual(['new1', 'new2', 'opened']);
    await d.close();
  });

  it('count as opened when they are downloaded by opening the article', async () => {
    const archived = doc({ id: 'archived', location: 'archive' });
    const d = await device([archived]);
    await d.open(archived);
    await d.sync(2);
    expect(await d.stored()).toEqual(['archived']);
    await d.close();
  });

  it('protects an older copy that was just opened when the fresh text is unreachable', async () => {
    const archived = doc({ location: 'archive', content_id: 2 });
    const d = await device([archived]);
    const server = await serve((_, res) => res.destroy());
    try {
      const old = { document_id: archived.id, content_id: 1, html: '<p>Older text</p>', images: [], opened_at: 0 };
      await d.r.db.put('content', old);
      await ensureContent(d.r, createApi(fetch, server.url), archived);
      await d.sync(2);
      expect(await d.stored()).toEqual([archived.id]);
      expect((await d.r.db.get('content', archived.id))?.html).toBe(old.html);
    } finally {
      server.close();
      await d.close();
    }
  });

  it('keeps articles opened or highlighted while a newer one downloads', async () => {
    const opened = doc({ id: 'opened' });
    const marked = doc({ id: 'marked' });
    const d = await device([opened, marked, doc({ id: 'old' })]);
    await d.sync(3);
    await d.r.db.put('documents', doc({ id: 'new' }));
    const server = await serve(async (_, res) => {
      await d.open(opened);
      await createMutations(d.r, () => {}).createHighlight({ documentId: marked.id, quote: 'marked', anchor: null, color: 'yellow' });
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: 'new', content_id: 1, html: '<p>new</p>' }));
    });
    try {
      const plan = await syncContent(d.r, createApi(fetch, server.url), { budget: 1 });
      expect(await d.stored()).toEqual(['marked', 'new', 'opened']);
      expect(plan.evict).toEqual(['old']);
    } finally {
      server.close();
      await d.close();
    }
  });
});
