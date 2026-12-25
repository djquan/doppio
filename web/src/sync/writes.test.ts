import { afterEach, expect, it } from 'vitest';
import type { Scope } from '../replica/events.ts';
import { countIdb } from '../testing/idb-count.ts';
import { requestOf } from './ops.ts';
import { newClient, replicaSnapshot, type Client } from './testing/harness.ts';
import { SimServer } from './testing/sim-server.ts';

it('repairs split characters in the context of a highlight queued by an older reader', () => {
  const anchor = { start: 33, end: 37, content_id: 1, prefix: '\ude80' + 'a'.repeat(31), suffix: 'b'.repeat(31) + '\ud83d' };
  const body = { document_id: 'd', quote: 'tree', note: 'Look up the species.', at: 1, anchor };
  const sent = requestOf({ type: 'putHighlight', id: 'h', body });
  expect(sent.body).toEqual({ ...body, anchor: { ...anchor, prefix: 'a'.repeat(31), suffix: 'b'.repeat(31) } });
});

const clients: Client[] = [];
afterEach(async () => {
  while (clients.length) await clients.pop()!.close();
});

/** A person with this many articles, who is up to date. */
async function library(size: number) {
  const server = new SimServer();
  for (let i = 0; i < size; i++) server.external.saveDocument(`d${i}`, `https://a.test/${i}`);
  const c = await newClient(server);
  clients.push(c);
  await c.engine.cycle({ force: true });
  return { server, c };
}

it.each([
  ['moves', (c: Client, i: number) => c.m.moveDocument(`d${i}`, 'later')],
  ['highlights on one article', (c: Client, i: number) => c.m.createHighlight({ documentId: 'd0', quote: `q${i}`, anchor: null, color: 'pink' })],
])('sends twice as many %s with about twice as much work', async (_, change) => {
  const requests: number[] = [];
  for (const size of [50, 100, 200]) {
    const { server, c } = await library(size);
    for (let i = 0; i < size; i++) await change(c, i);
    requests.push((await countIdb(() => c.engine.cycle({ force: true }))).requests);
    expect(await c.r.db.count('outbox')).toBe(0);
    expect(await replicaSnapshot(c.r)).toEqual(server.snapshot());
  }
  expect(requests[1]! / requests[0]!).toBeLessThan(2.5);
  expect(requests[2]! / requests[1]!).toBeLessThan(2.5);
}, 30_000);

/** The server fails on changes, so that what is queued stays on top of what it sends. */
const onlyReads = ({ method }: { method: string }) => (method === 'GET' ? 'none' : 'server-error');

it('does not show a highlight that arrives for an article whose deletion waits', async () => {
  const { server, c } = await library(1);
  await c.m.deleteDocument('d0');
  server.external.highlight('h1', 'd0');
  server.fault = onlyReads;
  await c.engine.cycle({ force: true });
  expect(await c.r.db.getAll('highlights')).toEqual([]);
});

it('shows a waiting highlight with its note when the article it is on comes back', async () => {
  const { server, c } = await library(1);
  const id = await c.m.createHighlight({ documentId: 'd0', quote: 'q', anchor: null, color: 'pink' });
  await c.m.editNote(id, '', 'mine');
  await c.m.editHighlight(id, { color: 'blue' });
  server.fault = onlyReads;
  const before = server.documents.get('d0')!;
  server.external.deleteDocument('d0');
  await c.engine.cycle({ force: true });
  server.documents.set('d0', { ...before, rev: ++server.rev });
  await c.engine.cycle({ force: true });
  expect(await c.r.db.getAll('highlights')).toMatchObject([{ id, document_id: 'd0', note: 'mine', color: 'blue' }]);
});

it('puts a read mark for many articles back on the one that changed elsewhere', async () => {
  const { server, c } = await library(3);
  await c.m.setSeen(['d0', 'd1', 'd2'], true);
  server.fault = onlyReads;
  server.external.patchDocument('d1', { tags: ['laptop'] });
  await c.engine.cycle({ force: true });
  expect(await c.r.db.get('documents', 'd1')).toMatchObject({ seen: true, tags: ['laptop'] });
});

it('does not tell readers about rows that say what they said before', async () => {
  const { server, c } = await library(2);
  await c.m.moveDocument('d0', 'later');
  const highlight = await c.m.createHighlight({ documentId: 'd0', quote: 'q', anchor: null, color: 'pink' });
  await c.m.editNote(highlight, '', 'n');
  const told: Scope[] = [];
  c.r.bus.listen((scopes) => void told.push(...scopes));
  await c.engine.cycle({ force: true });
  expect(server.highlights.get(highlight)!.value.note).toBe('n');
  expect(new Set(told)).toEqual(new Set(['outbox']));

  server.external.patchDocument('d1', { tags: ['laptop'] });
  await c.engine.cycle({ force: true });
  expect(told).toContain('documents');
  expect(await c.r.db.get('documents', 'd1')).toMatchObject({ tags: ['laptop'] });
});
