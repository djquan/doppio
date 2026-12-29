import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Op } from './ops.ts';
import { newClient, type Client } from './testing/harness.ts';
import { SimServer } from './testing/sim-server.ts';
import { enqueue } from './writes.ts';

let server: SimServer;
let c: Client;
const DOC = '01900000-0000-7000-8000-000000000001';
const HL = '01900000-0000-7000-8000-000000000002';

beforeEach(async () => {
  server = new SimServer();
  c = await newClient(server);
  server.external.saveDocument(DOC, 'https://a.test/1');
  server.external.highlight(HL, DOC);
  await c.engine.cycle({ force: true });
});
afterEach(() => c.close());

const note = async () => (await c.r.db.get('highlights', HL))?.note;
const queued = async () => (await c.r.db.getAll('outbox')).map((e) => e.op.type);

describe('a change that cannot be stored', () => {
  it('leaves nothing behind, not even the part that could', async () => {
    const before = await c.r.db.get('documents', DOC);
    const good: Op = { type: 'patchDocument', id: DOC, body: { location: 'archive', at: Date.now() } };
    const unstorable = { type: 'patchHighlight', id: HL, body: { note: () => 'not data', at: Date.now() } } as unknown as Op;
    await expect(enqueue(c.r, [good, unstorable])).rejects.toThrow();
    expect(await queued()).toEqual([]);
    expect(await c.r.db.get('documents', DOC)).toEqual(before);
  });
});

describe('editing a note', () => {
  it('replaces the text the person started from', async () => {
    await c.m.editNote(HL, '', 'mine');
    expect(await c.m.editNote(HL, 'mine', 'mine, longer')).toBe('mine, longer');
    expect(await note()).toBe('mine, longer');
  });
  it('keeps both texts when another device changed the note meanwhile', async () => {
    await c.m.editNote(HL, '', 'theirs');
    expect(await c.m.editNote(HL, '', 'mine')).toBe('theirs\n\nmine');
    expect(await note()).toBe('theirs\n\nmine');
  });
  it('keeps the other text when the person cleared the old one', async () => {
    await c.m.editNote(HL, '', 'theirs');
    expect(await c.m.editNote(HL, 'old', '')).toBe('theirs');
  });
  it('keeps both texts when two windows save at the same moment', async () => {
    await Promise.all([c.m.editNote(HL, '', 'one window'), c.m.editNote(HL, '', 'the other')]);
    expect(await note()).toBe('one window\n\nthe other');
    await c.engine.cycle({ force: true });
    expect(server.highlights.get(HL)!.value.note).toBe('one window\n\nthe other');
  });
  it('queues nothing when the text is already there', async () => {
    await c.m.editNote(HL, '', 'same');
    await c.m.editNote(HL, '', 'same');
    await c.m.editNote(HL, 'same', 'same');
    expect(await queued()).toEqual(['patchHighlight']);
  });
  it('takes a note that is too long only once both texts are together', async () => {
    const [theirs, mine] = ['t'.repeat(20_000), 'm'.repeat(20_000)];
    await c.m.editNote(HL, '', theirs);
    await c.m.editNote(HL, '', mine);
    await c.engine.cycle({ force: true });
    expect(server.highlights.get(HL)!.value.note).toBe(`${theirs}\n\n${mine}`);
    expect(await note()).toBe(`${theirs}\n\n${mine}`);
    expect(c.notices).toEqual([]);
  });
  it('is refused, with nothing queued, when the highlight is gone or the text is too long', async () => {
    await expect(c.m.editNote('missing', '', 'mine')).rejects.toThrow('This highlight was deleted.');
    await expect(c.m.editNote(HL, '', 'x'.repeat(20_001))).rejects.toThrow('at most 20,000 characters');
    expect(await queued()).toEqual([]);
  });
});

it('refuses what the server would refuse, before anything is queued', async () => {
  const long = 'x'.repeat(201);
  await expect(c.m.setDocumentTags(DOC, { before: [], tags: [long] })).rejects.toThrow('at most 64');
  await expect(c.m.editHighlight(HL, { before: [], tags: [long] })).rejects.toThrow('at most 64');
  await expect(c.m.editSubscription('s', { title: long })).rejects.toThrow('A feed name can have at most 200');
  await expect(c.m.editSubscription('s', { folder: long })).rejects.toThrow('A folder name can have at most 200');
  await expect(c.m.createHighlight({ documentId: DOC, quote: 'x'.repeat(20_001), anchor: null, color: 'blue' })).rejects.toThrow('A highlight can have at most 20,000');
  expect(await queued()).toEqual([]);
});

it('a page saved again after it was archived moves to where the person saved it', async () => {
  await c.m.moveDocument(DOC, 'archive');
  await c.engine.cycle({ force: true });
  server.now += 1000;
  await c.m.saveUrl('https://a.test/1', { location: 'later' });
  await c.engine.cycle({ force: true });
  expect(server.documents.get(DOC)!.value.location).toBe('later');
  expect((await c.r.db.getAll('documents')).map((d) => [d.id, d.location])).toEqual([[DOC, 'later']]);
});

describe('marks on many articles', () => {
  const ids = Array.from({ length: 1500 }, (_, i) => `d${i}`);
  const seenOnServer = () => ids.filter((id) => server.documents.get(id)!.value.seen).length;

  it('takes one request per thousand, for seen and for unseen', async () => {
    for (const id of ids) server.external.saveDocument(id, `https://a.test/${id}`);
    await c.engine.cycle({ force: true });
    await c.m.setSeen(ids, true);
    await c.m.setSeen(ids, false);
    expect(await queued()).toEqual(Array(4).fill('markSeen'));
    expect((await c.r.db.getAll('documents')).filter((d) => d.seen)).toEqual([]);
    await c.engine.cycle({ force: true });
    expect(await queued()).toEqual([]);
    expect(seenOnServer()).toBe(0);
    await c.m.setSeen(ids, true);
    await c.engine.cycle({ force: true });
    expect(seenOnServer()).toBe(1500);
  });
  it('from an older version of the app, without a word on which, means seen', async () => {
    await enqueue(c.r, [{ type: 'markSeen', body: { ids: [DOC], at: ++server.now } }]);
    expect((await c.r.db.get('documents', DOC))!.seen).toBe(true);
    await c.engine.cycle({ force: true });
    expect(server.documents.get(DOC)!.value.seen).toBe(true);
  });
});
