import { afterEach, beforeEach, expect, it } from 'vitest';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { countIdb } from '../testing/idb-count.ts';
import { closeReplica, openUserReplica, type Replica } from './replica.ts';
import { highlightView, relatedView, sharedTags } from './highlight-view.ts';

const start = new Date(2026, 11, 29).getTime();
let r: Replica;
beforeEach(async () => { r = await openUserReplica(crypto.randomUUID()); });
afterEach(() => closeReplica(r));

it('finds other articles by shared tags, takes their strongest passage and reads at most five titles', async () => {
  const seed = makeHighlight({ document_id: 'start', tags: ['ideas', 'walks', 'private'] });
  const sibling = makeHighlight({ document_id: 'start', tags: ['private'] });
  const best = makeHighlight({ document_id: 'a', tags: ['ideas', 'walks'], highlighted_at: 1 });
  const rows = [seed, sibling, best];
  for (const [i, id] of [...'abcdefgh'].entries()) {
    await r.db.put('documents', makeDoc({ id, title: 'Article ' + id }));
    rows.push(makeHighlight({ document_id: id, tags: ['walks'], highlighted_at: i + 2 }));
  }
  expect(sharedTags(rows)).toEqual(new Set(['ideas', 'walks']));
  for (const mark of rows) await r.db.put('highlights', mark);
  const counts = await countIdb(async () => {
    const items = await relatedView(r.db, seed.id);
    expect(items.map((item) => item.title)).toEqual(['Article a', 'Article h', 'Article g', 'Article f', 'Article e']);
    expect(items[0]?.mark).toEqual(best);
    expect(items[0]?.shared).toEqual(['ideas', 'walks']);
  });
  expect(counts.read.documents).toBe(5);
  await r.db.delete('highlights', seed.id);
  expect(await relatedView(r.db, seed.id)).toEqual([]);
});

it('matches the date of the highlight, its color, words and tags before looking up publications', async () => {
  const article = makeDoc({ subscription_id: 'morning', published_at: 1 });
  await r.db.put('documents', article);
  await r.db.put('subscriptions', {
    id: 'morning', kind: 'feed', feed_url: 'https://example.test/rss', site_url: null,
    title: 'Le Matin', folder: null, problem: null, created_at: start,
  });
  const data = { document_id: article.id, color: 'blue' as const, quote: 'Café by the sea', note: 'Remember the view', tags: ['places'] };
  const then = new Date(2026, 11, 23).getTime();
  const kept = makeHighlight({ ...data, highlighted_at: then });
  const other = makeDoc({ site_name: 'Daily News' });
  await r.db.put('documents', other);
  const list = [
    kept, makeHighlight({ ...data, highlighted_at: then - 1 }),
    makeHighlight({ ...data, highlighted_at: start, color: 'green' }),
    makeHighlight({ ...data, highlighted_at: start, tags: [] }),
    makeHighlight({ ...data, highlighted_at: start, quote: 'Coffee shop' }),
    makeHighlight({ ...data, highlighted_at: start, document_id: other.id }),
  ];
  for (const mark of list) await r.db.put('highlights', mark);
  const filter = { words: 'cafe view', publication: 'MATIN', color: 'blue', date: 'week', tag: 'places' } as const;
  const { highlights, filtered } = await highlightView(r.db, filter, 1, start);
  expect(highlights).toHaveLength(list.length);
  expect(filtered).toEqual([kept]);
  expect((await highlightView(r.db, filter, Infinity, start)).filtered).toEqual([kept]);
  expect((await highlightView(r.db, { ...filter, publication: 'Daily' }, 1, start)).filtered).toEqual([list[5]]);
});

it('uses current notes and reads only the first matching article headers for a text and color search', async () => {
  for (let i = 1; i <= 80; i++) {
    const doc = makeDoc({ title: 'Article ' + i });
    await r.db.put('documents', doc);
    await r.db.put('highlights', makeHighlight({ document_id: doc.id, color: 'green', note: 'A field notebook', highlighted_at: i }));
  }
  const counts = await countIdb(async () => {
    const result = await highlightView(r.db, { words: 'notebook', color: 'green' }, 5, start);
    expect(result.filtered).toHaveLength(80);
    expect(result.docs.size).toBe(5);
    expect([...result.docs.values()][0]?.title).toBe('Article 80');
  });
  expect(counts.read.documents).toBe(5);
  expect(counts.read.subscriptions).toBeUndefined();
  expect(counts.read.content).toBeUndefined();
});
