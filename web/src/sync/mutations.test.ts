import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { newClient, type Client } from './testing/harness.ts';
import { SimServer } from './testing/sim-server.ts';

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
  it('does not repeat a text that is part of the other', async () => {
    await c.m.editNote(HL, '', 'a longer thought');
    expect(await c.m.editNote(HL, 'x', 'longer')).toBe('a longer thought');
    expect(await c.m.editNote(HL, 'x', 'a longer thought, and more')).toBe('a longer thought, and more');
  });
  it('is refused, with nothing queued, when the highlight is gone or the text is too long', async () => {
    await expect(c.m.editNote('missing', '', 'mine')).rejects.toThrow('This highlight was deleted.');
    await expect(c.m.editNote(HL, '', 'x'.repeat(20_001))).rejects.toThrow('at most 20,000 characters');
    expect(await queued()).toEqual([]);
  });
});

it('refuses what the server would refuse, before anything is queued', async () => {
  const long = 'x'.repeat(201);
  await expect(c.m.setDocumentTags(DOC, [long])).rejects.toThrow('at most 64');
  await expect(c.m.editHighlight(HL, { tags: [long] })).rejects.toThrow('at most 64');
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
