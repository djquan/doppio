import { describe, expect, it } from 'vitest';
import { anchorFor } from './anchor.ts';
import { collapse, findCollapsedIn, resolveIn } from './quotes.ts';

describe('resolveIn', () => {
  const text = 'The cat sat. The cat ran. The cat slept.';
  it('uses the stored offsets when they still match', () => {
    const { quote, anchor } = anchorFor(text, { start: 13, end: 20 }, 1);
    expect(resolveIn(text, 1)({ quote, anchor })).toEqual({ start: 13, end: 20 });
  });
  it('finds the right copy of a repeated quote by its context after the text moved', () => {
    const { quote, anchor } = anchorFor(text, { start: 26, end: 33 }, 1);
    const moved = 'New intro. ' + text;
    const got = resolveIn(moved, 2)({ quote, anchor })!;
    expect(moved.slice(got.start, got.end)).toBe('The cat');
    expect(got.start).toBe(26 + 11);
  });
  it('keeps to its own place when the same words come earlier with other whitespace', () => {
    const anchor = { content_id: 1, start: 9, end: 16, prefix: 'cat ran. ', suffix: ' sat.' };
    expect(resolveIn('the cat. the\ncat sat.', 1)({ quote: 'the cat', anchor })).toEqual({ start: 9, end: 16 });
  });
  it('matches across changed whitespace', () => {
    expect(resolveIn('one   two\nthree', 1)({ quote: 'one two three', anchor: null })).toEqual({ start: 0, end: 15 });
  });
  it('gives up when the words are gone', () => {
    expect(resolveIn(text, 1)({ quote: 'a dog barked', anchor: null })).toBeNull();
  });
  it('uses only whole offsets inside the text even when slicing would give the same quote', () => {
    for (const [start, end] of [[-3, 3], [0, 400], [0.5, 3], [0, 3.5]] as const) {
      const anchor = { content_id: 1, start, end, prefix: '', suffix: '' };
      expect(resolveIn('abc', 1)({ quote: 'abc', anchor })).toEqual({ start: 0, end: 3 });
    }
  });
  it('finds a long quote even when every space has changed', () => {
    const quote = 'a '.repeat(9999) + 'b';
    const words = 'a\n\t'.repeat(9999) + 'b';
    expect(resolveIn('  ' + words + '  ', 1)({ quote })).toEqual({ start: 2, end: 2 + words.length });
  });
  it('uses the surrounding words to choose between passages with different whitespace', () => {
    const anchor = { content_id: 1, start: 0, end: 7, prefix: 'then ', suffix: ' sat' };
    const moved = 'the\ncat ran, then the   cat sat';
    const start = moved.lastIndexOf('the');
    expect(resolveIn(moved, 2)({ quote: 'the cat', anchor })).toEqual({ start, end: start + 9 });
  });
  it('considers overlapping matches and breaks ties in reading order', () => {
    const anchor = { content_id: 1, start: 1, end: 4, prefix: '', suffix: '' };
    expect(resolveIn('aaaa', 2)({ quote: 'aaa', anchor })).toEqual({ start: 1, end: 4 });
    expect(resolveIn('ababa', 2)({ quote: 'aba', anchor })).toEqual({ start: 0, end: 3 });
  });
});

const found = (text: string, quote: string, around: { start: number; prefix: string; suffix: string } | null = null) => {
  const span = findCollapsedIn(text)({ quote, around });
  return span && text.slice(span.start, span.end);
};

it('finds words whatever whitespace is in them, and gives back what is really there', () => {
  const text = '\n\n  One\ttwo  three\n\n\nfour five  six ';
  expect(found(text, 'One two')).toBe('One\ttwo');
  expect(found(text, 'two three four')).toBe('two  three\n\n\nfour');
  expect(found(text, 'four  five\nsix')).toBe('four five  six');
  expect(found(text, 'five')).toBe('five');
  expect(found(text, 'seven')).toBeNull();
});
it('finds every word of a text at its own place', () => {
  const text = Array.from({ length: 300 }, (_, i) => `w${i}.${[' ', '  ', '\n', '\n\t  '][(i * 7) % 4]}`).join('');
  const where = findCollapsedIn(text);
  for (let i = 0; i < 300; i++) expect(where({ quote: `w${i}.`, around: null })?.start).toBe(text.indexOf(`w${i}.`));
});
it('chooses between the same words by what is around them', () => {
  const text = 'first the\n  kettle sings, then the kettle rests';
  expect(found(text, 'the kettle', { start: 0, prefix: 'first ', suffix: ' sings' })).toBe('the\n  kettle');
  expect(findCollapsedIn(text)({ quote: 'the kettle', around: { start: 0, prefix: 'then ', suffix: '\nrests' } })?.start).toBe(text.lastIndexOf('the'));
});
it('measures distance from the saved position in the original text', () => {
  const text = ' '.repeat(120) + 'the\ncat and the\ncat';
  const around = { start: 120, prefix: '', suffix: '' };
  expect(findCollapsedIn(text)({ quote: 'the cat', around })).toEqual({ start: 120, end: 127 });
});
it('collapses each run of whitespace to one space', () => {
  expect(collapse('a \n b\tc d e')).toBe('a b c d e');
});
