import { openDB } from 'idb';
import { expect, it } from 'vitest';
import { dbNameFor, deleteReplica, imagesInUse, openReplica, unsentIn, VERSION } from './db.ts';

it('checking for unsent changes leaves a missing library alone', async () => {
  const user = crypto.randomUUID();
  expect(await unsentIn(user)).toBe(0);
  expect((await indexedDB.databases()).map((db) => db.name)).not.toContain(dbNameFor(user));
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
  await db.add('outbox', { op: { type: 'deleteHighlight', id: 'h' }, rev: 0 });
  expect(await unsentIn(user)).toBe(1);
  expect(await db.count('outbox')).toBe(1);
  db.close();
  await deleteReplica(user);
});
