import { expect, it } from 'vitest';
import { openReplica } from './db.ts';
import { keepRecovered, readRecoveryFile } from './recovery.ts';

const copy = { title: 'Water', quote: 'Rain', color: 'pink', note: 'Listen', tags: ['sky'] } as const;
const read = (rows: unknown) => readRecoveryFile(new Blob([JSON.stringify(rows)]));

it('imports Chrome’s pending notes as local passages and never applies deletions', async () => {
  const change = { quote: 'Rain', color: 'pink', note: 'Listen' };
  const removal = { quote: 'No longer saved', remove: true };
  const expected = { copies: [{ ...change, title: '', tags: [] }], fromExtension: true };
  expect(await read([change, removal, change])).toEqual(expected);
  expect(await read([removal, change])).toEqual(expected);
  expect(await read([removal])).toEqual({ problem: expect.stringContaining('only deletions') });
  for (const invalid of [copy, { ...change, id: 'extra' }, { ...change, remove: true }, { ...removal, remove: false },
    { ...removal, quote: '' }, { ...change, title: '' }, { ...change, color: 'other' }, { quote: 'Rain' }]) {
    expect(await read([change, invalid])).toHaveProperty('problem');
    expect(await read([invalid, change])).toHaveProperty('problem');
  }
});

it('recognizes both clients’ downloads and ignores repeated rows even when field order changes', async () => {
  const merged = { ...copy, note: '🌊'.repeat(20_001) };
  const other = { ...copy, title: 'Clouds' };
  expect(await read([copy, { tags: copy.tags, note: merged.note, quote: copy.quote, title: copy.title, color: copy.color }, merged, other])).toEqual({ copies: [copy, merged, other], fromExtension: false });
});

it('rejects the whole recovery file before writing if even one passage is unusable', async () => {
  for (const field of [
    { quote: ' ' }, { quote: '\ud800' }, { note: [] }, { title: null }, { color: 'purple' },
    { tags: [2] }, { tags: ['a', 'a'] }, { tags: [''] }, { tags: ['🌧'.repeat(65)] },
    { anchor: { start: 0 } }, { quote: '🌧'.repeat(20_001) }, { note: 'a'.repeat(200_001) },
  ]) {
    expect(await read([copy, { ...copy, ...field }])).toEqual({ problem: expect.stringContaining('highlight 2') });
  }
  for (const data of [[], {}, Array(5_001).fill(copy)]) expect(await read(data)).toHaveProperty('problem');
  for (const blob of [new Blob(['{']), new Blob([new Uint8Array([255])]), new Blob([new Uint8Array(5_242_881)])]) {
    expect(await readRecoveryFile(blob)).toHaveProperty('problem');
  }
});

it('concurrent recovery imports never duplicate a copy or change any server-bound work', async () => {
  const id = crypto.randomUUID();
  const a = await openReplica(id);
  const b = await openReplica(id);
  const other = await openReplica(crypto.randomUUID());
  try {
    const result = await read([copy, { ...copy, note: 'A second note' }]);
    if ('problem' in result) throw new Error(result.problem);
    const counts = await Promise.all([keepRecovered(a, result.copies), keepRecovered(b, result.copies)]);
    expect(counts.sort()).toEqual([0, 2]);
    expect(await a.getAll('recovered')).toEqual(result.copies);
    expect(await b.count('outbox')).toBe(0);
    expect(await a.count('highlights')).toBe(0);
    expect(await other.count('recovered')).toBe(0);
  } finally {
    a.close();
    b.close();
    other.close();
  }
});
