import { afterEach, beforeEach, expect, it } from 'vitest';
import { locationReader, unseenCounts, wantedOffline } from '../replica/queries.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { countIdb } from '../testing/idb-count.ts';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { createMutations } from './mutations.ts';
import { adoptExisting, applyServer, sweepMissing } from './writes.ts';

let r: Replica;
beforeEach(async () => {
  r = await openUserReplica(crypto.randomUUID());
});
afterEach(() => closeReplica(r));

it('keeps a note edit as a patch when a deletion matches the ID of a different kind of row', async () => {
  const doc = makeDoc({ id: 'article' });
  const mark = makeHighlight({ id: 'highlight', document_id: doc.id, note: 'old' });
  await applyServer(r, [{ type: 'document', document: doc }, { type: 'highlight', highlight: mark }]);
  await createMutations(r, () => {}).editNote(mark.id, 'old', 'new');
  const before = await r.db.getAll('outbox');
  expect(before.map((e) => e.op)).toMatchObject([{ type: 'patchHighlight', id: mark.id }]);
  await applyServer(r, [{ type: 'highlight_deleted', id: doc.id }, { type: 'document_deleted', id: mark.id }]);
  expect(await r.db.getAll('outbox')).toEqual(before);
  expect((await r.db.get('highlights', mark.id))?.note).toBe('new');
});

it('inserts a new page in an empty key range without reading each missing row', async () => {
  const docs = Array.from({ length: 500 }, (_, i) => makeDoc({ id: String(1500 - i), location: 'inbox' }));
  const page = docs.map((document) => ({ type: 'document' as const, document }));
  await applyServer(r, [{ type: 'document', document: makeDoc({ id: '0001', seen: true }) }]);
  const work = await countIdb(() => applyServer(r, page));
  // One document and one lookup write each, plus page bookkeeping.
  expect(work.requests).toBeLessThan(1050);
  expect((await unseenCounts(r.db)).inbox).toBe(500);
  const updated = page.map(({ document }, i) => ({ type: 'document' as const, document: { ...document, seen: i % 2 === 0 } }));
  const again = await countIdb(() => applyServer(r, updated));
  expect(again.requests).toBeLessThan(300);
  expect((await unseenCounts(r.db)).inbox).toBe(250);
});

it('keeps unrelated rows between the requested IDs out of the sync page', async () => {
  const docs = Array.from({ length: 500 }, (_, i) => makeDoc({ id: String(1000 + i), location: 'inbox' }));
  await applyServer(r, docs.map((document) => ({ type: 'document', document })));
  const page = docs.filter((_, i) => i % 10 === 0).map((doc) => ({ type: 'document' as const, document: { ...doc, seen: true } }));
  const work = await countIdb(() => applyServer(r, page));
  expect(work.read.documents).toBe(50);
  expect((await unseenCounts(r.db)).inbox).toBe(450);
  expect(await r.db.count('documents')).toBe(500);
});

it('reads only the missing highlight when a full download ends', async () => {
  const doc = makeDoc();
  const marks = Array.from({ length: 500 }, () => makeHighlight({ document_id: doc.id }));
  await applyServer(r, [{ type: 'document', document: doc }, ...marks.map((highlight) => ({ type: 'highlight' as const, highlight }))]);
  const keep = { documents: new Set([doc.id]), highlights: new Set(marks.slice(1).map((h) => h.id)), subscriptions: new Set<string>() };
  const work = await countIdb(() => sweepMissing(r, keep, 123));
  expect(work.read.highlights).toBe(1);
  expect((await r.db.getAll('outbox')).map((e) => e.op)).toMatchObject([{ type: 'putHighlight', id: marks[0]!.id }]);
  expect(await r.db.get('meta', 'cursor')).toBe(123);
});

it('queues every missing highlight across pages after a restore without a separate read for each', async () => {
  const doc = makeDoc();
  const marks = Array.from({ length: 1100 }, () => makeHighlight({ document_id: doc.id }));
  await applyServer(r, [{ type: 'document', document: doc }, ...marks.map((highlight) => ({ type: 'highlight' as const, highlight }))]);
  const keep = { documents: new Set([doc.id]), highlights: new Set<string>(), subscriptions: new Set<string>() };
  const work = await countIdb(() => sweepMissing(r, keep, 123));
  expect(work.requests).toBeLessThan(marks.length + 50);
  expect((await r.db.getAll('outbox')).map((e) => e.op)).toMatchObject(marks.map((h) => h.id).sort().map((id) => ({ type: 'putHighlight', id })));
  expect(await r.db.count('highlights')).toBe(marks.length);
});

it('changes counts once per article across local moves, undo, retries and remote edits', async () => {
  const a = makeDoc({ location: 'feed', subscription_id: 's' });
  const b = makeDoc({ location: 'feed', subscription_id: 't' });
  const add = [a, b].map((document) => ({ type: 'document' as const, document }));
  await applyServer(r, add);
  await applyServer(r, add);
  const m = createMutations(r, () => {});
  const counts = () => unseenCounts(r.db);
  expect(await counts()).toEqual({ feed: 2, inbox: 0, later: 0, bySubscription: { s: 1, t: 1 } });
  await m.setSeen([a.id, b.id], true);
  await applyServer(r, add);
  expect(await counts()).toEqual({ feed: 0, inbox: 0, later: 0, bySubscription: {} });
  await m.setSeen([a.id, b.id], false);
  await m.moveDocument(a.id, 'later');
  expect(await counts()).toEqual({ feed: 1, inbox: 0, later: 0, bySubscription: { t: 1 } });
  await m.undoMove(a.id, { location: 'feed', seen: false });
  expect((await counts()).feed).toBe(2);
  await m.deleteDocument(b.id);
  expect((await counts()).bySubscription).toEqual({ s: 1 });
  const changes: string[] = [];
  r.bus.listen((scopes) => changes.push(...scopes));
  await m.setProgress(a.id, 0.42);
  expect(changes).not.toContain('counts');
});

it('drops the temporary count on duplicate saves and the obsolete one after a restore', async () => {
  const doc = makeDoc({ location: 'later' });
  const duplicate = makeDoc({ location: 'inbox' });
  await applyServer(r, [doc, duplicate].map((document) => ({ type: 'document', document })));
  const inbox = locationReader();
  const later = locationReader();
  expect(await inbox(r, 'inbox')).toEqual([duplicate]);
  expect(await later(r, 'later')).toEqual([doc]);
  await adoptExisting(r, null, duplicate.id, { type: 'document', document: doc });
  expect((await wantedOffline(r.db, 10)).documents).toEqual([doc]);
  expect(await r.db.getAllKeys('lookup')).toEqual([doc.id]);
  expect(await unseenCounts(r.db)).toMatchObject({ inbox: 0, later: 1 });
  expect(await inbox(r, 'inbox')).toEqual([]);
  expect(await later(r, 'later')).toEqual([doc]);
  await sweepMissing(r, { documents: new Set(), subscriptions: new Set(), highlights: new Set() }, 123);
  expect(await unseenCounts(r.db)).toEqual({ inbox: 0, later: 0, feed: 0, bySubscription: {} });
  expect(await r.db.count('documents')).toBe(0);
  expect(await r.db.count('lookup')).toBe(0);
  expect(await later(r, 'later')).toEqual([]);
});

it('stops planning downloads at the last unread feed article, even after local edits', async () => {
  const feed = Array.from({ length: 100 }, (_, i) => makeDoc({ location: 'feed', seen: i !== 99, sort_at: i }));
  const newest = feed[99]!;
  await applyServer(r, feed.map((document) => ({ type: 'document', document })));
  const m = createMutations(r, () => {});
  const plan = (expected: typeof feed) => countIdb(async () => {
    expect((await wantedOffline(r.db, 200)).documents).toEqual(expected);
  });
  expect((await plan([newest])).read.documents).toBe(1);
  await m.setSeen([newest.id], true);
  expect((await plan([])).read.documents ?? 0).toBe(0);
  await m.setSeen([feed[0]!.id], false);
  expect((await wantedOffline(r.db, 200)).documents.map((d) => d.id)).toEqual([feed[0]!.id]);
});

it('checks only the page being saved and moves a match with different tracking parameters', async () => {
  const address = 'https://example.com/news?issue=1';
  const docs = Array.from({ length: 200 }, (_, i) => makeDoc({ url: address + '#/route/' + i }));
  docs.push(makeDoc({ url: address + '&utm_source=other#top', location: 'archive' }));
  await applyServer(r, docs.map((document) => ({ type: 'document', document })));
  const m = createMutations(r, () => {});
  const { read } = await countIdb(async () => {
    const id = await m.saveUrl(address + '&fbclid=token#chapter', { location: 'later' });
    expect((await r.db.getAll('outbox')).map((e) => e.op)).toMatchObject([
      { type: 'saveDocument', id },
      { type: 'patchDocument', id, body: { location: 'later' } },
    ]);
  });
  expect(read.documents).toBe(1);
});
