import { describe, expect, it } from 'vitest';
import { mergeNote } from './notes.ts';

/** The same cases are in crates/doppio-server/src/store/highlights.rs. */
const cases: [name: string, stored: string, was: string, typed: string, kept: string][] = [
  ['nothing changed meanwhile', 'a', 'a', 'b', 'b'],
  ['the note is cleared', 'a', 'a', '', ''],
  ['both wrote the same', 'b', 'a', 'b', 'b'],
  ['written apart', 'theirs', '', 'mine', 'theirs\n\nmine'],
  ['the same request again', 'theirs\n\nmine', '', 'mine', 'theirs\n\nmine'],
  ['the next edit of a merged note', 'theirs\n\nmine', 'mine', 'more', 'theirs\n\nmore'],
  ['my part of a merged note is cleared', 'theirs\n\nmine', 'mine', '', 'theirs'],
  ['clearing loses to a text written apart', 'theirs', 'old', '', 'theirs'],
  ['a text wins over clearing it elsewhere', '', 'old', 'mine', 'mine'],
  ['the end of a word is not my part', 'undermine', 'mine', 'more', 'undermine\n\nmore'],
];

describe('mergeNote', () => {
  it.each(cases)('%s', (_, stored, was, typed, kept) => {
    expect(mergeNote(stored, was, typed)).toBe(kept);
    expect(mergeNote(kept, was, typed), 'sent twice').toBe(kept);
  });
  it('never cuts a merged note', () => {
    const [theirs, mine] = ['t'.repeat(20_000), 'm'.repeat(20_000)];
    expect(mergeNote(theirs, '', mine)).toBe(`${theirs}\n\n${mine}`);
  });
});
