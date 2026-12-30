import { openDB } from 'idb';
import { expect, it } from 'vitest';
import { makeDoc } from '../testing/factories.ts';
import { countIdb } from '../testing/idb-count.ts';
import { dbNameFor, deleteReplica, discardReplica, imagesInUse, openReplica, unsentIn, VERSION } from './db.ts';

it('the last edit by a closing writer can veto deletion without changing the library version', async () => {
  const user = crypto.randomUUID();
  const name = dbNameFor(user);
  const db = await openReplica(user);
  const op = { type: 'deleteHighlight', id: 'h' } as const;
  const seq = await db.add('outbox', { op, rev: 0 });
  db.close();
  const writer = await openDB(name);
  writer.onversionchange = () => {
    const tx = writer.transaction('outbox', 'readwrite');
    void tx.store.put({ seq, op, rev: 1 });
    writer.close();
  };
  expect(await discardReplica(user, ({ revisions }) => revisions[0]?.[1] === 0)).toBe(false);
  const reopened = await openReplica(user);
  expect(reopened.version).toBe(VERSION);
  expect(await reopened.get('outbox', seq)).toEqual({ seq, rev: 1, op });
  reopened.close();
  expect(await discardReplica(user, ({ revisions }) => revisions[0]?.[1] === 1)).toBe(true);
  expect((await indexedDB.databases()).some((copy) => copy.name === name)).toBe(false);
});

it('indexes the second page of a long scan on upgrade without losing queued work or page pins', async () => {
  const user = crypto.randomUUID();
  const old = await openReplica(user, undefined, 15);
  const scan = makeDoc({ kind: 'pdf', word_count: 0, progress: 0.01, progress_at: 94 });
  const note = { type: 'patchHighlight', id: 'h', body: { note: 'The second page', at: 95 } } as const;
  await old.put('documents', scan);
  await old.put('lookup', {}, scan.id);
  await old.add('outbox', { op: note, rev: 1 });
  await old.put('pins', { pages: true }, scan.id);
  old.close();
  const db = await openReplica(user);
  try {
    expect(await db.getAllKeysFromIndex('lookup', 'by-reading')).toEqual([scan.id]);
    expect(await db.getAll('outbox')).toEqual([{ op: note, rev: 1, seq: 1 }]);
    expect(await db.get('pins', scan.id)).toEqual({ pages: true });
  } finally {
    db.close();
    await deleteReplica(user);
  }
});

it('the review interval upgrade keeps pending reviews, notes and PDF pins and rereads the library', async () => {
  const user = crypto.randomUUID();
  const old = await openReplica(user, undefined, 14);
  const review = { type: 'patchHighlight', id: 'h', body: { reviewed_at: 10, at: 10 } } as const;
  const note = { type: 'patchHighlight', id: 'h', body: { note: 'Still here', at: 20 } } as const;
  await old.add('outbox', { op: review, rev: 2 });
  await old.add('outbox', { op: note, rev: 1 });
  await old.put('pins', { pages: true }, 'doc');
  await old.put('meta', 42, 'cursor');
  old.close();
  const db = await openReplica(user);
  expect(await db.get('meta', 'cursor')).toBe(0);
  expect(await db.getAll('outbox')).toEqual([{ op: review, rev: 2, seq: 1 }, { op: note, rev: 1, seq: 2 }]);
  expect(await db.get('pins', 'doc')).toEqual({ pages: true });
  db.close();
  await deleteReplica(user);
});

it('a cancelled or failed last check never commits even when the queue is empty', async () => {
  const user = crypto.randomUUID();
  const db = await openReplica(user);
  await db.put('meta', 42, 'cursor');
  db.close();
  await expect(discardReplica(user, () => { throw new Error('Draft storage is unavailable'); })).rejects.toThrow();
  expect(await discardReplica(user, () => false)).toBe(false);
  const intact = await openReplica(user);
  expect(await intact.get('meta', 'cursor')).toBe(42);
  intact.close();
  await deleteReplica(user);
});

it('an unreadable queue keeps its library intact when removal fails', async () => {
  const user = crypto.randomUUID();
  const name = dbNameFor(user);
  const db = await openDB(name, VERSION, {
    upgrade(db) {
      db.createObjectStore('recovered');
    },
  });
  await db.put('recovered', 'still here', 3);
  db.close();
  await expect(discardReplica(user, () => true)).rejects.toThrow();
  const intact = await openDB(name);
  expect(intact.version).toBe(VERSION);
  expect(await intact.get('recovered', 3)).toBe('still here');
  intact.close();
  await deleteReplica(user);
});

it('checking for unsent changes leaves a missing library alone', async () => {
  const user = crypto.randomUUID();
  expect((await unsentIn(user)).count).toBe(0);
  expect((await indexedDB.databases()).map((db) => db.name)).not.toContain(dbNameFor(user));
});

it('counts recovered highlights before deleting a local copy even when its outbox is empty', async () => {
  const user = crypto.randomUUID();
  const db = await openReplica(user);
  await db.add('recovered', { quote: 'rain', title: 'Clouds', note: '', color: 'green', tags: [] });
  db.close();
  expect((await unsentIn(user)).count).toBe(1);
  expect((await unsentIn(crypto.randomUUID())).count).toBe(0);
  await deleteReplica(user);
  expect((await unsentIn(user)).count).toBe(0);
});

it('an empty database left by an earlier check can be scanned and opened', async () => {
  const user = crypto.randomUUID();
  (await openDB(dbNameFor(user))).close();
  expect(await imagesInUse()).toEqual(new Set());
  const db = await openReplica(user);
  expect(await db.count('outbox')).toBe(0);
  db.close();
  await deleteReplica(user);
});

it('checking a newer library counts its changes without upgrading or deleting it', async () => {
  const user = crypto.randomUUID();
  const db = await openReplica(user, undefined, VERSION + 1);
  const op = { type: 'deleteHighlight', id: 'h' } as const;
  const seq = await db.add('outbox', { op, rev: 0 });
  const first = await unsentIn(user);
  expect(first.count).toBe(1);
  expect(await unsentIn(user)).toEqual(first);
  await db.put('outbox', { op, seq, rev: 1 });
  expect((await unsentIn(user)).stamp).not.toBe(first.stamp);
  expect(await db.count('outbox')).toBe(1);
  db.close();
  await deleteReplica(user);
});

function oldLibrary(user: string, version: number) {
  return openDB(dbNameFor(user), version, {
    upgrade(db) {
      db.createObjectStore('documents', { keyPath: 'id' });
      db.createObjectStore('content', { keyPath: 'document_id' });
      db.createObjectStore('outbox', { keyPath: 'seq', autoIncrement: true });
      db.createObjectStore('meta');
      if (version === 5) db.createObjectStore('counts');
    },
  });
}

it.each([4, 5])('keeps offline images and unsent edits before and after opening a version %i library', async (version) => {
  const user = crypto.randomUUID();
  const old = await oldLibrary(user, version);
  const pending = { op: { type: 'deleteHighlight', id: 'h' }, rev: 1 };
  const pdf = {
    document_id: 'book', content_id: 15, html: 'the old text', images: ['/figure'], opened_at: 168,
    pages: [{ image_url: '/page', lines: [] }],
  };
  await old.add('outbox', pending);
  await old.put('meta', 77, 'cursor');
  await old.put('content', pdf);
  await old.put('content', { document_id: 'article', content_id: 9, html: 'a story', images: ['/figure'], opened_at: 0 });
  const tx = old.transaction('documents', 'readwrite');
  for (let i = 0; i < 520; i++) void tx.store.put({ id: String(i).padStart(3, '0'), location: 'archive', image_url: i === 519 ? '/last' : null });
  await tx.done;
  old.close();

  const expected = new Set(['/figure', '/page', '/last']);
  expect(await imagesInUse()).toEqual(expected);
  expect((await indexedDB.databases()).find((db) => db.name === dbNameFor(user))?.version).toBe(version);
  const db = await openReplica(user);
  try {
    expect(await db.get('meta', 'cursor')).toBe(0);
    expect(await db.getAll('outbox')).toEqual([{ ...pending, seq: 1 }]);
    expect(await db.get('content', 'book')).toEqual(pdf);
    expect(await db.getAll('contentInfo')).toEqual([
      { document_id: 'article', content_id: 9, images: ['/figure'], opened_at: 0, page_images: [] },
      { document_id: 'book', content_id: 15, images: ['/figure'], opened_at: 168, page_images: ['/page'] },
    ]);
    const { read } = await countIdb(async () => expect(await imagesInUse()).toEqual(expected));
    expect(read.content ?? 0).toBe(0);
    expect(read.documents).toBe(520);
  } finally {
    db.close();
    await deleteReplica(user);
  }
});

it('rolls back the whole upgrade when an old copy cannot be indexed', async () => {
  const user = crypto.randomUUID();
  const name = dbNameFor(user);
  const old = await oldLibrary(user, 5);
  await old.put('meta', 77, 'cursor');
  await old.add('outbox', { op: { type: 'deleteHighlight', id: 'h' }, rev: 1 });
  await old.put('content', { document_id: 'a', content_id: 1, html: 'keep me', images: [] });
  await old.put('content', { document_id: 'b', content_id: 2, html: 'damaged', images: [], pages: [null] });
  old.close();

  const trouble: string[] = [];
  const result = await openReplica(user, (reason) => trouble.push(reason)).then((db) => {
    db.close();
    return 'opened';
  }, () => 'rejected');
  const intact = await openDB(name);
  try {
    expect(result).toBe('rejected');
    expect(trouble).toEqual(['failed']);
    expect(intact.version).toBe(5);
    expect(intact.objectStoreNames.contains('contentInfo')).toBe(false);
    expect(await intact.get('meta', 'cursor')).toBe(77);
    expect(await intact.count('content')).toBe(2);
    expect(await intact.count('outbox')).toBe(1);
  } finally {
    intact.close();
    await deleteReplica(user);
  }
});
