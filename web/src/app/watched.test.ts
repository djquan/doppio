import 'fake-indexeddb/auto';
import { expect, it } from 'vitest';
import { openReplica } from '../replica/db.ts';
import { findDocument, highlightsAndArticles, highlightsOf, listByLocation, unseenCounts } from '../replica/queries.ts';
import { makeDoc } from '../testing/factories.ts';
import { watched } from './watched.ts';

it('names every store that a query reads, in every way there is to read one, and passes the answer on', async () => {
  const db = await openReplica('watched');
  const doc = makeDoc({ id: 'd1' });
  await db.put('documents', doc);
  await db.put('meta', 'd1', 'replaced:temp');
  const read = async <T>(query: (seen: typeof db) => Promise<T>) => {
    const stores = new Set<string>();
    const answer = await query(watched(db, (s) => stores.add(s)));
    return { answer, stores: [...stores].sort() };
  };
  expect(await read((d) => findDocument(d, 'temp'))).toEqual({ answer: doc, stores: ['documents', 'meta'] });
  expect(await read((d) => listByLocation(d, doc.location))).toEqual({ answer: [doc], stores: ['documents'] });
  expect((await read(unseenCounts)).stores).toEqual(['documents']);
  expect((await read(highlightsAndArticles)).stores).toEqual(['documents', 'highlights', 'meta']);
  expect(await read((d) => highlightsOf(d, 'd1'))).toEqual({ answer: [], stores: ['highlights'] });
  expect(await read((d) => d.count('content'))).toEqual({ answer: 0, stores: ['content'] });
  expect(await read((d) => d.transaction(['subscriptions', 'outbox']).objectStore('outbox').getAll())).toEqual({ answer: [], stores: ['outbox', 'subscriptions'] });
  db.close();
});
