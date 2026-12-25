import { afterEach, beforeEach, expect, it } from 'vitest';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { openReplica, replacedBy, type Db } from './db.ts';
import { findDocuments, highlightsAndArticles, listByLocation, unseenCounts } from './queries.ts';

let db: Db;
beforeEach(async () => {
  db = await openReplica(crypto.randomUUID());
});
afterEach(() => db.close());

it('lists one place, newest first, and by id where the times are equal', async () => {
  const docs = [
    makeDoc({ id: 'a', location: 'inbox', sort_at: 5 }),
    makeDoc({ id: 'c', location: 'inbox', sort_at: 7 }),
    makeDoc({ id: 'b', location: 'inbox', sort_at: 7 }),
    makeDoc({ id: 'd', location: 'later', sort_at: 9 }),
    makeDoc({ id: 'e', location: 'inbox', sort_at: 0 }),
  ];
  for (const d of docs) await db.put('documents', d);
  expect((await listByLocation(db, 'inbox')).map((d) => d.id)).toEqual(['c', 'b', 'a', 'e']);
  expect(await listByLocation(db, 'archive')).toEqual([]);
});

it('counts what is unseen in each place and feed, without books from Kindle', async () => {
  const docs = [
    makeDoc({ id: '1', location: 'inbox', seen: false }),
    makeDoc({ id: '2', location: 'inbox', seen: true }),
    makeDoc({ id: '3', location: 'inbox', seen: false, kind: 'book', content_state: 'none' }),
    makeDoc({ id: 'a', location: 'later', seen: false, kind: 'book' }),
    makeDoc({ id: '4', location: 'later', seen: false }),
    makeDoc({ id: '5', location: 'archive', seen: false }),
    makeDoc({ id: '6', location: 'feed', seen: false, subscription_id: 's' }),
    makeDoc({ id: '7', location: 'feed', seen: false, subscription_id: 's' }),
    makeDoc({ id: '8', location: 'feed', seen: false, subscription_id: 't' }),
    makeDoc({ id: '9', location: 'feed', seen: false, subscription_id: null }),
  ];
  for (const d of docs) await db.put('documents', d);
  expect(await unseenCounts(db)).toEqual({ inbox: 1, later: 2, feed: 4, bySubscription: { s: 2, t: 1 } });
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
  await db.put('meta', a.id, replacedBy('older'));
  await db.put('meta', 'older', replacedBy('first'));

  const reading = findDocuments(db, [b.id, 'gone', 'first', b.id]);
  await db.delete('documents', a.id);
  expect(await reading).toEqual([b, undefined, a, b]);
});
