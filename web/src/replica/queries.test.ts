import { openDB } from 'idb';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { applyServer } from '../sync/writes.ts';
import { countIdb } from '../testing/idb-count.ts';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { dbNameFor, openReplica, replacedBy, type Db } from './db.ts';
import { closeReplica, openUserReplica, type Replica } from './replica.ts';
import { relatedArticles } from './related.ts';
import { searchDocuments } from './search-documents.ts';
import { batches, continueReading, downloadedOrder, downloadedVersions, findDocuments, highlightsAndArticles, locationReader, offlineStatus, searchLocal, unseenCounts, wantedOffline } from './queries.ts';

let db: Db;
let replica: Replica;
beforeEach(async () => {
  replica = await openUserReplica(crypto.randomUUID());
  db = replica.db;
});
afterEach(() => closeReplica(replica));

it('skips a gap in downloads without losing the open article or a renamed neighbor', async () => {
  await db.put('meta', 'old', replacedBy('first'));
  await db.put('meta', 'real', replacedBy('old'));
  for (const id of ['a', 'real', 'another']) {
    await db.put('documents', makeDoc({ id }));
    await db.put('contentInfo', { document_id: id, content_id: 5, opened_at: 0, images: [], page_images: [] });
  }
  const gap = Array.from({ length: 8000 }, (_, i) => String(i));
  const work = await countIdb(async () => {
    const ids = await downloadedOrder(db, ['a', 'open', ...gap, 'first'], 'open');
    expect(ids).toEqual(['a', 'open', 'first']);
    const docs = await findDocuments(db, ids.slice(2));
    expect(await downloadedVersions(db, docs)).toEqual(new Map([['real', 5]]));
  });
  expect(work.read.documents).toBe(1);
  expect(work.read.contentInfo).toBe(1);
  expect(work.read.content).toBeUndefined();
  expect(work.requests).toBeLessThan(12);
});

it('ranks only downloads, preferring shared tags to author and publication without reading bodies', async () => {
  const source = makeDoc({ id: 'a', tags: ['Coast', 'river'], author: 'J. Lee', site_name: 'Port', subscription_id: 'bridge' });
  const docs = [
    source,
    makeDoc({ id: 'b', author: 'j. lee' }),
    makeDoc({ id: 'c', site_name: 'Port', sort_at: 5 }),
    makeDoc({ id: 'd', subscription_id: 'bridge', sort_at: 6 }),
    makeDoc({ id: 'e', tags: ['coast'] }),
    makeDoc({ id: 'f', kind: 'pdf', word_count: 0, tags: source.tags }),
    makeDoc({ id: 'g', source: 'kindle', tags: source.tags }),
    ...Array.from({ length: 140 }, (_, i) => makeDoc({ id: 'h' + i, site_name: 'Port', sort_at: 1 })),
    makeDoc({ id: 'z', tags: source.tags }),
  ];
  for (const doc of docs) {
    await db.put('documents', doc);
    await db.put('contentInfo', { document_id: doc.id, content_id: 1, opened_at: 0, images: [], page_images: [] });
  }
  await db.put('documents', makeDoc({ ...source, id: 'not-downloaded' }));
  const work = await countIdb(async () => {
    const matches = await relatedArticles(db, source);
    expect(matches.map((m) => m.document.id)).toEqual(['z', 'e', 'b', 'd', 'c']);
    expect(matches.map((m) => m.reason)).toEqual(['Tagged Coast, river', 'Tagged coast', 'By j. lee', 'Same feed', 'Port']);
  });
  expect(work.read.documents).toBe(docs.length - 1);
  expect(work.read.contentInfo).toBeUndefined();
  expect(work.read.content).toBeUndefined();
  expect(await relatedArticles(db, makeDoc({ kind: 'pdf' }))).toEqual([]);
  expect(await relatedArticles(db, source, () => false)).toEqual([]);
});

it('offers the five most recently opened unfinished copies without reading their bodies or the whole library', async () => {
  for (let i = 0; i < 100; i++) {
    const id = String(i);
    const progress = i === 98 ? 0.97 : i === 97 ? 0.02 : 0.5;
    await db.put('documents', makeDoc({ id, progress, content_id: 1, sort_at: 100 - i }));
    if (i !== 99) {
      await db.put('contentInfo', { document_id: id, content_id: 1, opened_at: i, images: [], page_images: [] });
    }
  }
  const work = await countIdb(async () => {
    expect((await continueReading(db)).map((d) => d.id)).toEqual(['96', '95', '94', '93', '92']);
  });
  expect(work.read.documents).toBe(7);
  expect(work.read.contentInfo).toBe(5);
  expect(work.read.content).toBeUndefined();
});

it('only selects scan images within the recent reading limit and automatic budget', async () => {
  const scans = Array.from({ length: 7 }, (_, i) =>
    makeDoc({ kind: 'pdf', word_count: 0, progress_at: 100 - i, progress: 0.5 }));
  await applyServer(replica, scans.map((document) => ({ type: 'document', document })));
  expect((await wantedOffline(db, 0)).scans).toEqual([]);
  expect((await wantedOffline(db, 2)).scans).toEqual(scans.slice(0, 2));
  expect((await wantedOffline(db, 20)).scans).toEqual(scans.slice(0, 5));
});

it('reserves at most five automatic downloads for recent reading across devices and keeps pins outside the budget', async () => {
  const reading = Array.from({ length: 7 }, (_, i) =>
    makeDoc({ id: String(i), location: 'archive', progress_at: 100 - i, progress: 0.5 }));
  const later = makeDoc({ location: 'later' });
  const finished = makeDoc({ location: 'archive', progress_at: 150, progress: 1 });
  const empty = makeDoc({ content_state: 'none', progress_at: 151, progress: 0.4 });
  await applyServer(replica, [empty, finished, later, ...reading].map((document) => ({ type: 'document', document })));
  await db.put('pins', true, '2');
  expect((await wantedOffline(db, 0)).documents.map((d) => d.id)).toEqual(['2']);
  expect((await wantedOffline(db, 2)).documents.map((d) => d.id)).toEqual(['2', '0', '1']);
  expect((await wantedOffline(db, 6)).documents.map((d) => d.id)).toEqual(['2', '0', '1', '3', '4', later.id]);
  expect(await continueReading(db)).toEqual([]);
  for (const { id } of reading) {
    await db.put('contentInfo', { document_id: id, content_id: 1, opened_at: 0, images: [], page_images: [] });
  }
  expect(await continueReading(db)).toEqual(reading.slice(0, 5));
  await applyServer(replica, [{ type: 'document', document: { ...reading[0]!, progress: 1 } }]);
  expect(await continueReading(db)).toEqual(reading.slice(1, 6));
});

it('skips older copies and empty articles when filling Continue reading from local opening times', async () => {
  const docs = [
    makeDoc({ id: 'current', progress: 0.5 }),
    makeDoc({ id: 'older', progress: 0.5, content_id: 2 }),
    makeDoc({ id: 'empty', progress: 0.5, content_state: 'none' }),
  ];
  for (const [index, doc] of docs.entries()) {
    await db.put('documents', doc);
    await db.put('contentInfo', { document_id: doc.id, content_id: 1, opened_at: index + 1, images: [], page_images: [] });
  }
  expect((await continueReading(db)).map((d) => d.id)).toEqual(['current']);
});

it('omits automatic downloads until someone opens them', async () => {
  await db.put('documents', makeDoc({ id: 'a', progress: 0.5 }));
  await db.put('contentInfo', { document_id: 'a', content_id: 1, opened_at: 0, images: [], page_images: [] });
  expect(await continueReading(db)).toEqual([]);
});

it('finds older unfinished downloads in recent order when the newest ones are finished or missing', async () => {
  const tx = db.transaction(['documents', 'contentInfo'], 'readwrite');
  for (let i = 1; i <= 500; i++) {
    const id = String(i).padStart(3, '0');
    if (i !== 7) void tx.objectStore('documents').put(makeDoc({ id, progress: i <= 8 ? 0.5 : 1 }));
    void tx.objectStore('contentInfo').put({ document_id: id, content_id: 1, opened_at: Math.ceil(i / 2), images: [], page_images: [] });
  }
  await tx.done;
  expect((await continueReading(db)).map((d) => d.id)).toEqual(['008', '006', '005', '004', '003']);
  const cancelled = await countIdb(async () => {
    let checks = 0;
    expect(await continueReading(db, () => ++checks < 3)).toEqual([]);
  });
  expect(cancelled.read.documents).toBeLessThan(100);
  expect(cancelled.read.content).toBeUndefined();
});

it('lists one place, newest first, and by id where the times are equal', async () => {
  const docs = [
    makeDoc({ id: 'a', location: 'inbox', sort_at: 5 }),
    makeDoc({ id: 'c', location: 'inbox', sort_at: 7 }),
    makeDoc({ id: 'b', location: 'inbox', sort_at: 7 }),
    makeDoc({ id: 'd', location: 'later', sort_at: 9 }),
    makeDoc({ id: 'e', location: 'inbox', sort_at: 0 }),
    makeDoc({ id: 'f', location: 'inbox', sort_at: -1 }),
  ];
  for (const d of docs) await db.put('documents', d);
  const list = locationReader();
  expect((await list(replica, 'inbox')).map((d) => d.id)).toEqual(['c', 'b', 'a', 'e', 'f']);
  expect(await list(replica, 'archive')).toEqual([]);
});

it('fills the offline budget with Later, then Inbox, then unseen feed items, newest first', async () => {
  const later = makeDoc({ location: 'later', sort_at: 5 });
  const inbox = makeDoc({ location: 'inbox', sort_at: 9, seen: true });
  const book = makeDoc({ kind: 'book', source: 'file', location: 'later', sort_at: 4 });
  const pdf = makeDoc({ kind: 'pdf', location: 'inbox', sort_at: 8 });
  const feedNew = makeDoc({ location: 'feed', sort_at: 100 });
  const feedOld = makeDoc({ location: 'feed', sort_at: -1 });
  const feedSeen = makeDoc({ location: 'feed', seen: true, sort_at: 200 });
  const archived = makeDoc({ location: 'archive' });
  const kindle = makeDoc({ kind: 'book', content_state: 'none', location: 'inbox' });
  const docs = [feedOld, pdf, archived, feedSeen, inbox, kindle, later, book, feedNew];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  const expected = [later, book, inbox, pdf, feedNew, feedOld];
  for (let budget = 0; budget <= 7; budget++) expect((await wantedOffline(db, budget)).documents).toEqual(expected.slice(0, budget));
});

it('finds older unread items beyond a long run of seen feed items without any duplicates', async () => {
  const newest = makeDoc({ location: 'feed', sort_at: 4000 });
  const oldest = makeDoc({ location: 'feed', sort_at: 0 });
  const seen = Array.from({ length: 2100 }, (_, i) => makeDoc({ location: 'feed', sort_at: i + 1, seen: true }));
  await applyServer(replica, [newest, oldest, ...seen].map((document) => ({ type: 'document', document })));
  const { read } = await countIdb(async () => {
    expect((await wantedOffline(db, 2)).documents).toEqual([newest, oldest]);
  });
  expect(read.documents).toBe(2);
}, 15_000);

it('returns a full page of common matches without copying hundreds of other articles', async () => {
  const tx = db.transaction('documents', 'readwrite');
  for (let i = 0; i < 600; i++) void tx.store.put(makeDoc({ title: 'Island ' + i }));
  await tx.done;
  const { read } = await countIdb(async () => {
    expect(await searchLocal(db, 'island', undefined, () => true)).toHaveLength(40);
  });
  expect(read.documents).toBeLessThanOrEqual(128);
  expect(read.highlights ?? 0).toBe(0);
});

it('reuses complete offline searches only until another tab edits or deletes an article', async () => {
  const first = makeDoc({ title: 'Northern island' });
  await applyServer(replica, [{ type: 'document', document: first }]);
  const source = searchDocuments();
  const find = (db: Db, q: string) => searchLocal(db, q, 'articles', () => true, source(db));
  expect(await find(db, 'island')).toHaveLength(1);
  const work = await countIdb(async () => expect(await find(db, 'north')).toHaveLength(1));
  expect(work.read.documents ?? 0).toBe(0);
  const tab = await openUserReplica(replica.userId);
  const other = await openUserReplica(crypto.randomUUID());
  try {
    await applyServer(other, [{ type: 'document', document: makeDoc({ title: 'Quiet valley' }) }]);
    expect(await find(other.db, 'island')).toEqual([]);
    expect(await find(db, 'island')).toHaveLength(1);
    await applyServer(tab, [{ type: 'document', document: { ...first, title: 'Southern beach' } }]);
    expect(await find(db, 'island')).toEqual([]);
    expect(await find(db, 'south')).toHaveLength(1);
    await applyServer(tab, [{ type: 'document_deleted', id: first.id }]);
    expect(await find(db, 'beach')).toEqual([]);
  } finally {
    closeReplica(other);
    closeReplica(tab);
  }
});

it('still searches metadata larger than the cache without retaining it for the next query', async () => {
  const docs = Array.from({ length: 81 }, (_, i) => makeDoc({ id: String(i), title: 'Field notes', excerpt: 'x'.repeat(100_000) }));
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  const source = searchDocuments();
  const find = (words: string) => searchLocal(db, words, 'articles', () => true, source(db));
  expect(await find('island')).toEqual([]);
  const work = await countIdb(async () => expect(await find('field')).toHaveLength(40));
  expect(work.read.documents).toBe(64);
});

it('never reuses a partial scan or a scan that raced a write', async () => {
  const docs = Array.from({ length: 100 }, (_, index) => makeDoc({ id: String(index).padStart(3, '0'), title: 'Island ' + index }));
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  const source = searchDocuments();
  expect(await searchLocal(db, 'island', 'articles', () => true, source(db))).toHaveLength(40);
  const scan = source(db);
  expect((await scan.next()).value).toHaveLength(64);
  await applyServer(replica, [{ type: 'document', document: { ...docs[0]!, title: 'Meadow' } }]);
  expect((await scan.next()).value).toHaveLength(36);
  expect((await scan.next()).done).toBe(true);
  expect(await searchLocal(db, 'meadow', 'articles', () => true, source(db))).toHaveLength(1);
});

it('reads each document once across batches and stops after a search is abandoned', async () => {
  const tx = db.transaction('documents', 'readwrite');
  const ids = Array.from({ length: 1100 }, (_, i) => String(i).padStart(5, '0'));
  for (const id of ids) void tx.store.put(makeDoc({ id, seen: false, location: 'inbox' }));
  await tx.done;
  const seen: string[] = [];
  for await (const rows of batches(db, 'documents', () => true)) {
    expect(rows.length).toBeLessThan(ids.length);
    seen.push(...rows.map((d) => d.id));
  }
  expect(seen).toEqual(ids);

  let active = true;
  const search = batches(db, 'documents', () => active);
  expect((await search.next()).done).toBe(false);
  active = false;
  db.close();
  expect((await search.next()).done).toBe(true);
});

it('indexes progress already pulled by version 12 without losing a queued edit or a pin', async () => {
  const user = crypto.randomUUID();
  const old = await openDB(dbNameFor(user), 12, {
    upgrade(db) {
      db.createObjectStore('documents', { keyPath: 'id' });
      db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
      db.createObjectStore('meta');
      db.createObjectStore('pins');
      db.createObjectStore('counts');
      const lookup = db.createObjectStore('lookup');
      lookup.createIndex('by-page', 'page');
      lookup.createIndex('by-download', 'download');
    },
  });
  const pending = { op: { type: 'patchDocument', id: 'a', body: { at: 12, seen: true } }, rev: 1 };
  const reading = makeDoc({ id: 'a', location: 'archive', progress_at: 11, progress: 0.35 });
  await old.put('documents', reading);
  await old.put('lookup', {}, reading.id);
  await old.put('meta', 42, 'cursor');
  await old.put('pins', true, 'pinned');
  await old.add('outbox', pending);
  old.close();
  const next = await openReplica(user);
  try {
    expect(await next.get('meta', 'cursor')).toBe(0);
    expect(await next.get('pins', 'pinned')).toBe(true);
    expect(await next.getAll('outbox')).toEqual([{ ...pending, seq: 1 }]);
    expect((await wantedOffline(next, 1)).documents).toEqual([reading]);
  } finally {
    next.close();
  }
});

it('upgrades unseen counts across batches without changing pending edits or counting Kindle books', async () => {
  const user = crypto.randomUUID();
  const old = await openDB(dbNameFor(user), 4, {
    upgrade(db) {
      db.createObjectStore('documents', { keyPath: 'id' });
      db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
      db.createObjectStore('meta');
    },
  });
  const pending = { op: { type: 'deleteHighlight', id: 'h' }, rev: 1 };
  await old.put('meta', 77, 'cursor');
  await old.add('outbox', pending);
  const docs = [
    makeDoc({ id: '1', location: 'inbox', seen: false }),
    makeDoc({ id: '2', location: 'inbox', seen: true }),
    makeDoc({ id: '3', location: 'inbox', seen: false, kind: 'book', content_state: 'none' }),
    makeDoc({ id: 'a', location: 'later', seen: false, kind: 'book', url: 'https://example.test/?utm_source=source' }),
    makeDoc({ id: '4', location: 'later', seen: false }),
    makeDoc({ id: '5', location: 'archive', seen: false }),
    makeDoc({ id: '6', location: 'feed', seen: false, subscription_id: 's' }),
    makeDoc({ id: '7', location: 'feed', seen: false, subscription_id: 's' }),
    makeDoc({ id: '8', location: 'feed', seen: false, subscription_id: 't' }),
    makeDoc({ id: '9', location: 'feed', seen: false, subscription_id: null }),
  ];
  const tx = old.transaction('documents', 'readwrite');
  for (const doc of docs) void tx.store.put(doc);
  for (let i = 0; i < 1100; i++) void tx.store.put(makeDoc({ id: 'x' + i, location: 'inbox' }));
  await tx.done;
  old.close();
  const upgraded = await openReplica(user);
  expect(await unseenCounts(upgraded)).toEqual({ inbox: 1101, later: 2, feed: 4, bySubscription: { s: 2, t: 1 } });
  expect(await upgraded.getKeyFromIndex('lookup', 'by-page', 'https://example.test/')).toBe('a');
  expect((await wantedOffline(upgraded, 3)).documents.map((doc) => doc.id)).toEqual(['4', 'a', 'x1099']);
  expect(await upgraded.get('meta', 'cursor')).toBe(0);
  expect(await upgraded.getAll('outbox')).toEqual([{ ...pending, seq: 1 }]);
  upgraded.close();
});

it('distinguishes current pinned downloads from pending and older copies without reading article bodies', async () => {
  const docs = [makeDoc({ title: 'West' }), makeDoc({ title: 'North' }), makeDoc({ title: 'South' })];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  for (const [i, doc] of docs.entries()) {
    await db.put('pins', true, doc.id);
    if (i < 2) await db.put('contentInfo', {
      document_id: doc.id, content_id: doc.content_id - i, opened_at: 0, images: [], page_images: [],
    });
  }
  const calls = await countIdb(async () => {
    const { pins } = await offlineStatus(db);
    expect(pins.filter((p) => p.current).map((p) => p.title)).toEqual(['West']);
  });
  expect(calls.read.content).toBeUndefined();
});

it('stops looking up pins after leaving the offline list', async () => {
  const tx = db.transaction(['pins', 'documents'], 'readwrite');
  for (let i = 0; i < 400; i++) {
    const doc = makeDoc();
    void tx.objectStore('pins').put(true, doc.id);
    void tx.objectStore('documents').put(doc);
  }
  await tx.done;
  let checks = 0;
  const work = await countIdb(async () => {
    await offlineStatus(db, () => ++checks === 1);
  });
  expect(work.read.documents).toBeGreaterThan(0);
  expect(work.read.documents).toBeLessThan(400);
  expect(work.read.content).toBeUndefined();
});

it('reads only the article titles requested for a page while keeping the full highlight count', async () => {
  const articles = Array.from({ length: 75 }, () => makeDoc());
  const tx = db.transaction(['documents', 'highlights'], 'readwrite');
  for (const [i, doc] of articles.entries()) {
    await tx.objectStore('documents').put(doc);
    await tx.objectStore('highlights').put(makeHighlight({ document_id: doc.id, highlighted_at: i }));
  }
  await tx.done;
  const calls = await countIdb(async () => {
    const { highlights, docs } = await highlightsAndArticles(db, (all) => all.slice(0, 5));
    expect(highlights).toHaveLength(articles.length);
    expect([...docs.values()]).toEqual(articles.slice(-5).reverse());
  });
  expect(calls.read.documents).toBe(5);
  expect(calls.requests).toBeLessThan(20);
  expect((await highlightsAndArticles(db)).docs.size).toBe(articles.length);
});

it('reads the article and its highlights from the same side of a concurrent replacement', async () => {
  const article = makeDoc({ id: 'local' });
  const mark = makeHighlight({ document_id: article.id });
  await db.put('documents', article);
  await db.put('highlights', mark);

  const reading = highlightsAndArticles(db);
  const tx = db.transaction(['documents', 'highlights', 'meta'], 'readwrite');
  await tx.objectStore('documents').delete(article.id);
  await tx.objectStore('documents').put({ ...article, id: 'existing' });
  await tx.objectStore('highlights').put({ ...mark, document_id: 'existing' });
  await tx.objectStore('meta').put('existing', replacedBy(article.id));
  await tx.done;

  const before = await reading;
  expect(before.highlights).toEqual([mark]);
  expect(before.docs.get(mark.document_id)).toEqual(article);
  const after = await highlightsAndArticles(db);
  expect(after.highlights[0]?.document_id).toBe('existing');
  expect(after.docs.get('existing')?.title).toBe(article.title);
});

it('keeps order and missing positions across replacements and a concurrent deletion', async () => {
  const a = makeDoc();
  const b = makeDoc();
  await db.put('documents', a);
  await db.put('documents', b);
  await db.put('documents', makeDoc({ id: 'first', title: 'Superseded copy' }));
  await db.put('meta', a.id, replacedBy('older'));
  await db.put('meta', 'older', replacedBy('first'));

  const reading = findDocuments(db, [b.id, 'gone', 'first', b.id]);
  await db.delete('documents', a.id);
  expect(await reading).toEqual([b, undefined, a, b]);
});

it('finds highlights beyond a full page of offline articles and looks up their titles', async () => {
  const doc = makeDoc({ title: 'Island winds' });
  await db.put('documents', doc);
  for (let i = 0; i < 40; i++) await db.put('documents', makeDoc({ title: 'Wind ' + i }));
  const highlight = makeHighlight({ document_id: doc.id, note: 'Wind in the sails' });
  await db.put('highlights', highlight);
  for (const scope of [undefined, 'articles'] as const) {
    const hits = await searchLocal(db, 'wind', scope, () => true);
    expect(hits).toHaveLength(40);
    expect(hits.every((hit) => hit.type === 'document')).toBe(true);
  }
  expect(await searchLocal(db, 'wind', 'highlights', () => true)).toMatchObject([
    { type: 'highlight', highlight, document_title: doc.title },
  ]);
  expect(await searchLocal(db, 'sails', 'articles', () => true)).toEqual([]);
  expect(await searchLocal(db, 'sails', undefined, () => true)).toMatchObject([{ document_title: doc.title }]);
  expect(await searchLocal(db, 'wind', 'highlights', () => false)).toEqual([]);
});

it('rereads only changed articles when another tab updates a long feed', async () => {
  const docs = Array.from({ length: 1000 }, (_, n) => makeDoc({ id: String(n), location: 'feed', sort_at: n }));
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  const readFeed = locationReader();
  const list = () => readFeed(replica, 'feed');
  expect(await list()).toHaveLength(1000);
  const other = await openUserReplica(replica.userId);
  try {
    const moved = { ...docs[1]!, sort_at: 3000, progress: 0.2 };
    await applyServer(other, [
      { type: 'document', document: moved },
      { type: 'document_deleted', id: '2' },
    ]);
    const revised = { ...moved, progress: 0.8 };
    const added = makeDoc({ id: 'a', location: 'feed', sort_at: 3000 });
    await applyServer(other, [{ type: 'document', document: revised }, { type: 'document', document: added }]);
    const { read } = await countIdb(async () => {
      const fresh = await list();
      expect(fresh).toHaveLength(1000);
      expect(fresh.slice(0, 3)).toEqual([added, revised, docs[999]]);
      expect(fresh.some((d) => d.id === '2')).toBe(false);
    });
    expect(read.documents).toBe(2);
  } finally {
    closeReplica(other);
  }
});

it('falls back to a fresh list for a large change or a different library', async () => {
  const list = locationReader();
  const old = makeDoc({ id: 'same', title: 'Mine' });
  await applyServer(replica, [{ type: 'document', document: old }]);
  expect(await list(replica, 'inbox')).toEqual([old]);
  const added = Array.from({ length: 200 }, (_, i) => makeDoc({ id: 'b' + i, sort_at: i }));
  await applyServer(replica, [
    { type: 'document_deleted', id: old.id },
    ...added.map((document) => ({ type: 'document' as const, document })),
  ]);
  expect(await locationReader()(replica, 'inbox')).toEqual([...added].reverse());
  expect(await list(replica, 'inbox')).toEqual([...added].reverse());
  const other = await openUserReplica(crypto.randomUUID());
  try {
    const theirs = makeDoc({ id: 'same', title: 'A different reader' });
    await applyServer(other, [{ type: 'document', document: theirs }]);
    expect(await list(other, 'inbox')).toEqual([theirs]);
    expect(await list(replica, 'inbox')).toEqual([...added].reverse());
  } finally {
    closeReplica(other);
  }
});

it('reopening a feed rereads only the articles another tab moved while the reader was away', async () => {
  const articles = Array.from({ length: 400 }, (_, i) => makeDoc({ location: 'feed', sort_at: i }));
  await applyServer(replica, articles.map((document) => ({ type: 'document', document })));
  const first = await locationReader()(replica, 'feed');
  expect(first).toHaveLength(400);
  expect(await locationReader()(replica, 'inbox')).toEqual([]);
  const moved = { ...first[0]!, location: 'later' as const };
  const other = await openUserReplica(replica.userId);
  try {
    await applyServer(other, [{ type: 'document', document: moved }]);
    const next = await countIdb(async () => {
      expect(await locationReader()(replica, 'feed')).toEqual(first.slice(1));
      expect(await locationReader()(replica, 'feed')).toEqual(first.slice(1));
    });
    expect(next.read.documents).toBe(1);
    expect(next.read.meta).toBe(2);
    expect(await locationReader()(replica, 'later')).toEqual([moved]);
    expect(first[0]?.location).toBe('feed');
  } finally {
    closeReplica(other);
  }
});

it('a new session for the same user never reuses the previous session’s list', async () => {
  const fresh = makeDoc({ title: 'Last session', location: 'feed' });
  await applyServer(replica, [{ type: 'document', document: fresh }]);
  expect(await locationReader()(replica, 'feed')).toEqual([fresh]);
  const another = await openUserReplica(replica.userId);
  try {
    const next = await countIdb(async () => expect(await locationReader()(another, 'feed')).toEqual([fresh]));
    expect(next.read.documents).toBe(1);
  } finally {
    closeReplica(another);
  }
});
