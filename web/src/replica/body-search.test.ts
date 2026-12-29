import { afterEach, beforeEach, expect, it } from 'vitest';
import { applyServer } from '../sync/writes.ts';
import { countIdb } from '../testing/idb-count.ts';
import { makeDoc } from '../testing/factories.ts';
import { searchLocal } from './queries.ts';
import { closeReplica, openUserReplica, type Replica } from './replica.ts';

let replica: Replica;
beforeEach(async () => {
  replica = await openUserReplica(crypto.randomUUID());
});
afterEach(() => closeReplica(replica));

async function saved(id: string, html: string) {
  const document = makeDoc({ id, title: 'A ferry crossing', tags: ['journeys'] });
  await applyServer(replica, [{ type: 'document', document }]);
  await replica.db.put('content', { document_id: id, content_id: document.content_id, html });
}

it('finds text beyond the excerpt and combines it with article tags without returning markup', async () => {
  await saved('a', '<p>Many words.</p>'.repeat(1000) + '<p>Our ca<em>fé</em> &amp; teahouse</p><p>東京港</p>');
  const results = await searchLocal(replica.db, 'journeys cafe 東京', undefined, () => true);
  expect(results).toHaveLength(1);
  expect(results[0]).toMatchObject({ type: 'document', document: { id: 'a' } });
  const parts = results[0]!.snippet;
  expect(parts.filter((p) => p.matched).map((p) => p.text)).toEqual(['café', '東京']);
  expect(parts.map((p) => p.text).join('')).toContain('Our café & teahouse 東京港');
});

it('does not search attributes or content from missing documents, or load text for highlight searches', async () => {
  await saved('a', '<a href="https://hidden.test/" title="1 > hidden">Crossing</a>');
  await replica.db.put('content', { document_id: 'gone', content_id: 1, html: '<p>hidden</p>' });
  expect(await searchLocal(replica.db, 'hidden', 'articles', () => true)).toEqual([]);
  const { read } = await countIdb(async () => {
    expect(await searchLocal(replica.db, 'crossing', 'highlights', () => true)).toEqual([]);
    expect(await searchLocal(replica.db, 'crossing', 'articles', () => true)).toHaveLength(1);
  });
  expect(read.content ?? 0).toBe(0);
});

it('cancels a long search before its next body and never returns a partial match', async () => {
  for (let i = 0; i < 10; i++) await saved(String(i), '<p>The gulls landed.</p>');
  let checks = 0;
  const { read } = await countIdb(async () => {
    expect(await searchLocal(replica.db, 'gulls', 'articles', () => ++checks < 9)).toEqual([]);
  });
  expect(read.content).toBeGreaterThan(0);
  expect(read.content).toBeLessThan(10);
});

it('finds terms across chunk boundaries without turning the middle of a word into a match', async () => {
  const prefix = 'a'.repeat(16380);
  await saved('boundary', '<p>' + prefix + ' archipelago</p><p>' + prefix + ' 終点</p>');
  expect(await searchLocal(replica.db, 'archipelago 終点', 'articles', () => true)).toHaveLength(1);
  expect(await searchLocal(replica.db, 'hipelago', 'articles', () => true)).toEqual([]);
});

it('keeps the snippet of a very long unbroken passage small', async () => {
  await saved('long', '<p>Here is a ' + 'b'.repeat(1_000_000) + '</p>');
  const [hit] = await searchLocal(replica.db, 'bbb', 'articles', () => true);
  expect(hit?.snippet.some((part) => part.matched)).toBe(true);
  expect(hit!.snippet.map((part) => part.text).join('').length).toBeLessThan(400);
});
