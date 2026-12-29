import 'fake-indexeddb/auto';
import { expect, it } from 'vitest';
import { closeReplica, openUserReplica } from '../replica/replica.ts';
import { findDocument, highlightsAndArticles, highlightsOf, locationReader, unseenCounts } from '../replica/queries.ts';
import { makeDoc } from '../testing/factories.ts';
import { watched } from './watched.ts';

it('names every store that a query reads, in every way there is to read one, and passes the answer on', async () => {
  const replica = await openUserReplica('watched');
  const { db } = replica;
  const doc = makeDoc({ id: 'd1' });
  await db.put('documents', doc);
  await db.put('meta', 'd1', 'replaced:temp');
  const read = async <T>(query: (seen: typeof db) => Promise<T>) => {
    const stores = new Set<string>();
    const answer = await query(watched(db, (s) => stores.add(s)));
    return { answer, stores: [...stores].sort() };
  };
  expect(await read((d) => findDocument(d, 'temp'))).toEqual({ answer: doc, stores: ['documents', 'meta'] });
  const list = locationReader();
  expect(await read((d) => list({ ...replica, db: d }, doc.location))).toEqual({ answer: [doc], stores: ['documents', 'meta'] });
  expect((await read(unseenCounts)).stores).toEqual(['counts']);
  expect((await read(highlightsAndArticles)).stores).toEqual(['documents', 'highlights', 'meta']);
  expect(await read((d) => highlightsOf(d, 'd1'))).toEqual({ answer: [], stores: ['highlights'] });
  expect(await read((d) => d.count('content'))).toEqual({ answer: 0, stores: ['content'] });
  expect(await read((d) => d.transaction(['subscriptions', 'outbox']).objectStore('outbox').getAll())).toEqual({ answer: [], stores: ['outbox', 'subscriptions'] });
  closeReplica(replica);
});
