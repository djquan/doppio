import { describe, expect, it } from 'vitest';
import { createApi } from '../api/client.ts';
import { deleteReplica, imagesInUse, type ContentRow, type Db } from '../replica/db.ts';
import { closeReplica, openUserReplica } from '../replica/replica.ts';
import { ensureContent, ensurePages, imagesIn, planContent, syncContent } from './content.ts';
import { adoptExisting, applyServer, sweepMissing } from './writes.ts';
import { createMutations } from './mutations.ts';
import { makeDoc } from '../testing/factories.ts';
import { serve } from '../testing/http-server.ts';
import { countIdb } from '../testing/idb-count.ts';

const doc = makeDoc;

async function cache(db: Db, row: ContentRow, opened_at: number) {
  const tx = db.transaction(['content', 'contentInfo'], 'readwrite');
  await tx.objectStore('content').put(row);
  await tx.objectStore('contentInfo').put({
    document_id: row.document_id,
    content_id: row.content_id,
    opened_at,
    images: [],
    page_images: row.pages?.map((p) => p.image_url) ?? [],
  });
  await tx.done;
}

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
    await applyServer(r, [{ type: 'document', document: pdf }]);
    const server = await serve((_, res) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: 'other', content_id: pdf.content_id, html: 'other text', pages: [] }));
    });
    try {
      const api = createApi(fetch, server.url);
      expect(await ensureContent(r, api, pdf)).toBe('offline');
      expect(await r.db.get('content', pdf.id)).toBeUndefined();
      const body = { document_id: pdf.id, content_id: pdf.content_id, html: 'my text' };
      await cache(r.db, body, 42);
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
    await applyServer(r, [{ type: 'document', document: pdf }]);
    const current = action === 'updated' ? 2 : 1;
    const pages = [{ width: 10, height: 20, image_url: '/page', lines: [] }];
    const server = await serve(async (_, res) => {
      if (action === 'deleted') await applyServer(r, [{ type: 'document_deleted', id: pdf.id }]);
      else {
        await applyServer(r, [{ type: 'document', document: { ...pdf, content_id: current } }]);
        await cache(r.db, { document_id: pdf.id, content_id: current, html: 'pdf', pages }, 42);
      }
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: pdf.id, content_id: 1, html: 'pdf' }));
    });
    try {
      await syncContent(r, createApi(fetch, server.url), { budget: 1 });
      const stored = await r.db.get('content', pdf.id);
      const info = await r.db.get('contentInfo', pdf.id);
      if (action === 'deleted') expect([stored, info]).toEqual([undefined, undefined]);
      else {
        expect(stored).toMatchObject({ content_id: current, pages });
        expect(info).toMatchObject({ content_id: current, page_images: ['/page'], opened_at: 42 });
      }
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
    await applyServer(r, docs.map((document) => ({ type: 'document', document })));
    const api = createApi(fetch, server.url);
    const stored = async () => {
      const ids = await r.db.getAllKeys('content');
      expect(await r.db.getAllKeys('contentInfo')).toEqual(ids);
      return ids;
    };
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

  it('keeps PDF page images until the restored library drops their document', async () => {
    const pdf = doc({ kind: 'pdf' });
    const d = await device([pdf]);
    const pages = [{ width: 10, height: 20, image_url: '/saved-page', lines: [] }];
    const server = await serve((_, res) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: pdf.id, content_id: pdf.content_id, pages }));
    });
    try {
      await d.open(pdf);
      const body = await d.r.db.get('content', pdf.id);
      const before = await d.r.db.get('contentInfo', pdf.id);
      expect(await ensurePages(d.r, createApi(fetch, server.url), body!)).toEqual(pages);
      expect(await d.r.db.get('contentInfo', pdf.id)).toEqual({ ...before, page_images: ['/saved-page'] });
      expect((await imagesInUse()).has('/saved-page')).toBe(true);
      await sweepMissing(d.r, { documents: new Set(), highlights: new Set(), subscriptions: new Set() }, 1);
      expect(await d.stored()).toEqual([]);
      expect((await imagesInUse()).has('/saved-page')).toBe(false);
    } finally {
      server.close();
      await d.close();
    }
  });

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

  it('does not read article text or PDF pages when everything is already here', async () => {
    const docs = Array.from({ length: 30 }, (_, i) => doc({ id: `b${i}` }));
    const d = await device(docs);
    await d.sync(100);
    expect(d.asked.length).toBe(30);
    const { read } = await countIdb(() => d.sync(100));
    expect(read.contentInfo).toBe(30);
    expect(read.content ?? 0).toBe(0);
    expect(d.asked.length).toBe(30);
    await d.close();
  });

  it('make room for newer ones, but not the one that was just opened', async () => {
    const [old, opened] = [doc({ id: 'old', sort_at: 1 }), doc({ id: 'opened', sort_at: 2 })];
    const d = await device([old, opened]);
    await d.sync(2);
    const { read } = await countIdb(() => d.open(opened));
    expect(read.content ?? 0).toBe(0);
    expect((await d.r.db.get('content', opened.id))?.html).toBe('<p>opened</p>');
    await applyServer(d.r, ['new1', 'new2'].map((id) => ({ type: 'document', document: doc({ id, sort_at: 10 }) })));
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
      const old = { document_id: archived.id, content_id: 1, html: '<p>Older text</p>' };
      await cache(d.r.db, old, 0);
      await ensureContent(d.r, createApi(fetch, server.url), archived);
      await d.sync(2);
      expect(await d.stored()).toEqual([archived.id]);
      expect((await d.r.db.get('content', archived.id))?.html).toBe(old.html);
    } finally {
      server.close();
      await d.close();
    }
  });

  it('keeps a readable fallback for each interrupted download until its replacement arrives', async () => {
    const originals = [doc({ id: 'old-a' }), doc({ id: 'old-b' })];
    const d = await device(originals);
    const broken = await serve((req, res) => {
      if (req.url?.includes('new-b')) return void res.destroy();
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: 'new-a', content_id: 1, html: '<p>new-a</p>' }));
    });
    try {
      await d.sync(2);
      const next = [doc({ id: 'new-a' }), doc({ id: 'new-b' })];
      await applyServer(d.r, next.map((document) => ({ type: 'document', document })));
      const api = createApi(fetch, broken.url);
      const interrupted = await syncContent(d.r, api, { budget: 2, online: () => false });
      expect(interrupted.evict).toEqual([]);
      expect(await d.stored()).toEqual(['old-a', 'old-b']);
      const partial = await syncContent(d.r, api, { budget: 2 });
      expect(partial.evict).toHaveLength(1);
      const kept = await d.stored();
      expect(kept).toHaveLength(2);
      expect(kept).toContain('new-a');
      expect((await d.r.db.get('content', kept[1]!))?.html).toContain('old-');
      await d.sync(2);
      expect(await d.stored()).toEqual(['new-a', 'new-b']);
    } finally {
      broken.close();
      await d.close();
    }
  });

  it('keeps pinned articles in addition to the automatic budget across a restart and a duplicate save', async () => {
    const saved = doc({ id: 'saved', location: 'archive' });
    const copy = doc({ id: 'copy', location: 'later' });
    const inbox = doc({ id: 'inbox' });
    const d = await device([saved, copy, inbox]);
    try {
      const m = createMutations(d.r, () => {});
      expect(await m.pinOffline(copy.id, true)).toBe('waiting');
      await d.sync(1);
      expect(await d.stored()).toEqual(['copy', 'inbox']);
      expect(await m.pinOffline(copy.id, true)).toBe('ready');
      await adoptExisting(d.r, null, copy.id, { type: 'document', document: saved });
      await d.sync(1);
      expect(await d.stored()).toEqual(['inbox', 'saved']);
      expect(await d.r.db.count('outbox')).toBe(0);
      closeReplica(d.r);
      const reopened = await openUserReplica(d.r.userId);
      try {
        expect(await reopened.db.getAllKeys('pins')).toEqual(['saved']);
        await sweepMissing(reopened, { documents: new Set([inbox.id]), highlights: new Set(), subscriptions: new Set() }, 13);
        expect(await reopened.db.count('pins')).toBe(0);
        expect(await reopened.db.getAllKeys('content')).toEqual(['inbox']);
      } finally {
        closeReplica(reopened);
      }
    } finally {
      await d.close();
    }
  });

  it('honors an offline pin added while a replacement downloads and releases it after unpinning', async () => {
    const saved = doc({ id: 'saved' });
    const d = await device([saved]);
    const m = createMutations(d.r, () => {});
    await d.sync(1);
    await applyServer(d.r, [{ type: 'document', document: doc({ id: 'new' }) }]);
    const server = await serve(async (_, res) => {
      await m.pinOffline(saved.id, true);
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ document_id: 'new', content_id: 1, html: '<p>new</p>' }));
    });
    try {
      await syncContent(d.r, createApi(fetch, server.url), { budget: 1 });
      expect(await d.stored()).toEqual(['new', 'saved']);
      expect(await m.pinOffline(saved.id, false)).toBe('removed');
      await d.sync(1);
      expect(await d.stored()).toEqual(['new']);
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
    await applyServer(d.r, [{ type: 'document', document: doc({ id: 'new' }) }]);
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
