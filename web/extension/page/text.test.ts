import { expect, it } from 'vitest';
import { collapse, finderIn } from './text.ts';

const found = (text: string, quote: string, around: { start: number; prefix: string; suffix: string } | null = null) => {
  const span = finderIn(text)({ quote, around });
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
  const where = finderIn(text);
  for (let i = 0; i < 300; i++) expect(where({ quote: `w${i}.`, around: null })?.start).toBe(text.indexOf(`w${i}.`));
});
it('chooses between the same words by what is around them', () => {
  const text = 'first the\n  kettle sings, then the kettle rests';
  expect(found(text, 'the kettle', { start: 0, prefix: 'first ', suffix: ' sings' })).toBe('the\n  kettle');
  expect(finderIn(text)({ quote: 'the kettle', around: { start: 0, prefix: 'then ', suffix: '\nrests' } })?.start).toBe(text.lastIndexOf('the'));
});
it('collapses each run of whitespace to one space', () => {
  expect(collapse('a \n b\tc d e')).toBe('a b c d e');
});
