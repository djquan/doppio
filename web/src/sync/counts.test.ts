import { afterEach, beforeEach, expect, it } from 'vitest';
import { locationReader, unseenCounts, wantedOffline } from '../replica/queries.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { countIdb } from '../testing/idb-count.ts';
import { makeDoc } from '../testing/factories.ts';
import { createMutations } from './mutations.ts';
import { adoptExisting, applyServer, sweepMissing } from './writes.ts';

let r: Replica;
beforeEach(async () => {
  r = await openUserReplica(crypto.randomUUID());
});
afterEach(() => closeReplica(r));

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
  expect(await wantedOffline(r.db, 10)).toEqual([doc]);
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
    expect(await wantedOffline(r.db, 200)).toEqual(expected);
  });
  expect((await plan([newest])).read.documents).toBe(1);
  await m.setSeen([newest.id], true);
  expect((await plan([])).read.documents ?? 0).toBe(0);
  await m.setSeen([feed[0]!.id], false);
  expect((await wantedOffline(r.db, 200)).map((d) => d.id)).toEqual([feed[0]!.id]);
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
