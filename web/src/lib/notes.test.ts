import { describe, expect, it } from 'vitest';
import cases from './note-cases.json';
import { mergeNote } from './notes.ts';

describe('mergeNote', () => {
  it.each(cases)('$name', ({ stored, was, typed, kept }) => {
    expect(mergeNote(stored, was, typed)).toBe(kept);
    expect(mergeNote(kept, was, typed), 'sent twice').toBe(kept);
  });
  it('never cuts a merged note', () => {
    const [theirs, mine] = ['t'.repeat(20_000), 'm'.repeat(20_000)];
    expect(mergeNote(theirs, '', mine)).toBe(`${theirs}\n\n${mine}`);
  });
});
