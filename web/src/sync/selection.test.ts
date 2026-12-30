import { afterEach, beforeEach, expect, it } from 'vitest';
import { uuidv7 } from '../lib/uuid.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { createMutations, type Mutations } from './mutations.ts';
import { adoptExisting, applyServer } from './writes.ts';

let replica: Replica;
let actions: Mutations;

beforeEach(async () => {
  replica = await openUserReplica(uuidv7());
  actions = createMutations(replica, () => {});
});
afterEach(() => closeReplica(replica));

const read = (id: string) => replica.db.get('documents', id);

it('upgrading a text pin to a full PDF survives bulk undo and never queues a server change', async () => {
  const pdf = makeDoc({ kind: 'pdf', source: 'file' });
  const article = makeDoc();
  await applyServer(replica, [pdf, article].map((document) => ({ type: 'document', document })));
  const batch = await actions.pinSelected([pdf.id]);
  await actions.pinOffline(pdf.id, 'pages');
  expect(await actions.undoPins(batch)).toBe(0);
  expect(await replica.db.get('pins', pdf.id)).toEqual({ pages: true });
  await expect(actions.pinOffline(article.id, 'pages')).rejects.toThrow('available');
  expect(await replica.db.count('outbox')).toBe(0);
  await actions.pinOffline(pdf.id, false);
  expect(await replica.db.count('pins')).toBe(0);
});

const copy = { title: 'Pier', quote: 'Along the bank', note: 'In summer', color: 'green', tags: ['river'] } as const;
it('two restores of a recovered passage leave one new highlight and keep the local copy', async () => {
  const doc = makeDoc();
  const saved = { ...copy, tags: [...copy.tags] };
  const earlier = makeHighlight({ ...saved, document_id: doc.id, note: 'A different thought' });
  await applyServer(replica, [{ type: 'document', document: doc }, { type: 'highlight', highlight: earlier }]);
  const key = await replica.db.add('recovered', saved);
  const results = await Promise.all([actions.restoreRecovered(doc.id, key), actions.restoreRecovered(doc.id, key)]);
  expect(results).toEqual([true, false]);
  expect(await replica.db.get('recovered', key)).toEqual(saved);
  expect(await replica.db.get('highlights', earlier.id)).toEqual(earlier);
  const fresh = (await replica.db.getAll('highlights')).filter((h) => h.id !== earlier.id);
  expect(fresh).toEqual([expect.objectContaining({
    quote: saved.quote, note: saved.note, color: saved.color, tags: saved.tags, document_id: doc.id, anchor: null,
  })]);
  expect((await replica.db.getAll('outbox')).map((entry) => entry.op.type)).toEqual(['putHighlight']);
});

it('a missing article, a Kindle import and a cleared copy cannot be used to restore a passage', async () => {
  const doc = makeDoc();
  const kindle = makeDoc({ source: 'kindle' });
  await applyServer(replica, [doc, kindle].map((document) => ({ type: 'document', document })));
  const key = await replica.db.add('recovered', { ...copy, tags: [...copy.tags] });
  await expect(actions.restoreRecovered('missing', key)).rejects.toThrow('article');
  await expect(actions.restoreRecovered(kindle.id, key)).rejects.toThrow('article');
  await replica.db.delete('recovered', key);
  await expect(actions.restoreRecovered(doc.id, key)).rejects.toThrow('copy');
  expect(await replica.db.count('outbox')).toBe(0);
  expect(await replica.db.count('highlights')).toBe(0);
});

it('pinning a selection skips unavailable text, resolves duplicates and respects later pins', async () => {
  const [first, second, third, temp, missing, scan] = [
    makeDoc(), makeDoc(), makeDoc(), makeDoc(), makeDoc({ content_state: 'none' }), makeDoc({ kind: 'pdf', word_count: 0 }),
  ] as const;
  const docs = [first, second, third, temp, missing, scan];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  await adoptExisting(replica, null, temp.id, { type: 'document', document: third });
  await actions.pinOffline(first.id, true);
  const batch = await actions.pinSelected([...docs.map((d) => d.id), 'gone']);
  expect(batch.added).toEqual([second.id, third.id]);
  expect(batch.waiting).toBe(2);
  expect(batch.unavailable).toBe(3);
  await actions.pinOffline(second.id, false);
  await actions.pinOffline(second.id, true);
  expect(await actions.undoPins(batch)).toBe(1);
  expect(await actions.undoPins(batch)).toBe(0);
  expect(await replica.db.getAllKeys('pins')).toEqual([first.id, second.id].sort());
  expect(await replica.db.count('outbox')).toBe(0);
});

it('undoing a batch after a duplicate save leaves a preexisting pin on the surviving article', async () => {
  const first = makeDoc();
  const temp = makeDoc();
  await applyServer(replica, [first, temp].map((document) => ({ type: 'document', document })));
  await actions.pinOffline(first.id, true);
  const batch = await actions.pinSelected([temp.id]);
  await adoptExisting(replica, null, temp.id, { type: 'document', document: first });
  expect(await actions.undoPins(batch)).toBe(0);
  expect(await replica.db.getAllKeys('pins')).toEqual([first.id]);
});

it('undoing a highlight deletion never brings back a missing article', async () => {
  const document = makeDoc();
  const highlight = makeHighlight({ document_id: document.id, note: 'My note' });
  await applyServer(replica, [{ type: 'document', document }, { type: 'highlight', highlight }]);
  const removed = await actions.deleteHighlight(highlight.id);
  expect(removed).toEqual(highlight);
  await actions.deleteDocument(document.id);
  expect(await actions.undoDeleteHighlight(removed!)).toBe(false);
  expect(await replica.db.count('highlights')).toBe(0);
  expect((await replica.db.getAll('outbox')).map((entry) => entry.op.type)).toEqual(['deleteHighlight', 'deleteDocument']);
});

it('undo uses the surviving article when a temporary save has since been adopted', async () => {
  const document = makeDoc();
  const real = makeDoc();
  const highlight = makeHighlight({ document_id: document.id, reviewed_at: 25, review_interval_days: 7 });
  await applyServer(replica, [{ type: 'document', document }, { type: 'highlight', highlight }]);
  await actions.editNote(highlight.id, '', 'Last thought');
  const removed = await actions.deleteHighlight(highlight.id);
  await adoptExisting(replica, null, document.id, { type: 'document', document: real });
  expect(await actions.undoDeleteHighlight(removed!)).toBe(true);
  const [restored] = await replica.db.getAll('highlights');
  expect(restored!.id).not.toBe(highlight.id);
  expect(restored).toEqual({ ...highlight, id: restored!.id, document_id: real.id, note: 'Last thought' });
});

it('refuses the whole selection when one article has no room for a new tag', async () => {
  const docs = [makeDoc(), makeDoc({ tags: Array.from({ length: 50 }, (_, i) => 'tag' + i) })];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  await expect(actions.editSelected(docs, { type: 'addTag', tag: 'shore' })).rejects.toThrow('at most 50 tags');
  expect(await replica.db.count('outbox')).toBe(0);
  expect(await Promise.all(docs.map((d) => read(d.id)))).toEqual(docs);
});

it('undo removes only the tag that the batch added to each article', async () => {
  const first = makeDoc({ tags: ['shore'] });
  const second = makeDoc({ tags: ['dusk'] });
  const docs = [first, second];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  const add = { type: 'addTag', tag: 'shore' } as const;
  const changed = await actions.editSelected(docs, add);
  expect(changed.map((d) => d.id)).toEqual([second.id]);
  await applyServer(replica, [{ type: 'document', document: { ...second, tags: ['sky'] } }]);
  expect((await read(second.id))?.tags).toEqual(['sky', 'shore']);
  await actions.editSelected(changed, add, true);
  expect((await read(first.id))?.tags).toEqual(['shore']);
  expect((await read(second.id))?.tags).toEqual(['sky']);
  expect(await replica.db.count('outbox')).toBe(2);
});

it('a duplicate is archived once and a later move wins over undo', async () => {
  const temporary = makeDoc();
  const real = makeDoc();
  const moved = makeDoc();
  const docs = [temporary, real, moved];
  await applyServer(replica, docs.map((document) => ({ type: 'document', document })));
  await adoptExisting(replica, null, temporary.id, { type: 'document', document: real });
  await actions.moveDocument(moved.id, 'later');
  const archive = { type: 'archive' } as const;
  const changed = await actions.editSelected(docs, archive);
  expect(changed.map((d) => d.id)).toEqual([real.id]);
  expect((await read(real.id))?.location).toBe('archive');
  await actions.moveDocument(real.id, 'later');
  expect(await actions.editSelected(changed, archive, true)).toEqual([]);
  expect(await replica.db.count('outbox')).toBe(3);
  expect((await read(real.id))?.location).toBe('later');
  expect((await read(moved.id))?.location).toBe('later');
});
