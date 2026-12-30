import { afterEach, beforeEach, expect, it } from 'vitest';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { makeDoc } from '../testing/factories.ts';
import { applyServer, enqueue } from './writes.ts';

const doc = makeDoc({ id: 'one', content_id: 5, kind: 'article' });
const place = (offset: number, content_id = doc.content_id) => ({ content_id, offset });
let r: Replica;
beforeEach(async () => {
  r = await openUserReplica(crypto.randomUUID());
  await applyServer(r, [{ type: 'document', document: doc }]);
});
afterEach(() => closeReplica(r));

const save = (at: number, progress: number, reading_position?: ReturnType<typeof place>) =>
  enqueue(r, [{ type: 'patchDocument', id: doc.id, body: { at, progress, reading_position } }]);

it('a reread keeps both timestamps in the queue and shows the highest percentage with the latest passage', async () => {
  await save(10, 0.8, place(90));
  await save(20, 0.3, place(30));
  const combined = { progress: 0.8, reading_position: place(30) };
  expect(await r.db.get('documents', doc.id)).toMatchObject({ ...combined, progress_at: 20 });
  expect(await r.db.getAll('outbox')).toMatchObject([
    { op: { body: { progress: 0.8, reading_position: place(90), at: 10 } } },
    { op: { body: { progress: 0.3, reading_position: place(30), at: 20 } } },
  ]);
  await applyServer(r, [{ type: 'document', document: { ...doc, progress_at: 25, progress: 0.4, reading_position: place(35) } }]);
  expect(await r.db.get('documents', doc.id)).toMatchObject({ progress_at: 25, progress: 0.8, reading_position: place(35) });
});

it.each([[9, 15], [15, 9]])('keeps the higher offset in a clock tie between %i and %i', async (a, b) => {
  await save(10, 0.6, place(a));
  await save(10, 0.5, place(b));
  const expected = { progress: 0.6, reading_position: place(15) };
  expect(await r.db.get('documents', doc.id)).toMatchObject(expected);
  expect(await r.db.getAll('outbox')).toMatchObject([{ op: { body: expected } }]);
});

it('preserves a reset before another offline reading and never folds across article versions', async () => {
  await save(10, 0.8, place(90));
  await save(20, 0);
  await save(30, 0.2, place(22));
  await save(40, 0.9, place(99, 4));
  expect(await r.db.get('documents', doc.id)).toMatchObject({ progress_at: 30, progress: 0.2, reading_position: place(22) });
  expect(await r.db.getAll('outbox')).toMatchObject([
    { op: { body: { progress: 0.8 } } }, { op: { body: { progress: 0 } } },
    { op: { body: { progress: 0.2 } } }, { op: { body: { progress: 0.9 } } },
  ]);
});
