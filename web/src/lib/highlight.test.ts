import { expect, it } from 'vitest';
import type { Highlight } from '../api/types.ts';
import { asText, byPlace, locationOf } from './highlight.ts';

const h = (id: string, more: Partial<Highlight>): Highlight => ({ id, document_id: 'd', source: 'kindle', quote: id, note: '', color: 'yellow', tags: [], highlighted_at: 5, ...more });
const sorted = (...all: Highlight[]) => all.sort(byPlace).map(({ id }) => id);

it('puts highlights in the order of the text, and those of one location by id', () => {
  expect(sorted(h('b', { position: 7 }), h('a', { position: 7 }), h('c', { position: 2 }))).toEqual(['c', 'a', 'b']);
  const anchor = (start: number) => ({ content_id: 1, start, end: start + 1, prefix: '', suffix: '' });
  expect(sorted(h('a', { anchor: anchor(9) }), h('b', { anchor: anchor(3) }))).toEqual(['b', 'a']);
});

it('names the location of a Kindle highlight only', () => {
  expect(locationOf(h('a', { position: 3001 }))).toBe('Location 3,001');
  expect(locationOf(h('a', { position: null }))).toBe('');
  expect(locationOf(h('a', { source: 'doppio', position: 3 }))).toBe('');
});

it('copies what there is', () => {
  expect(asText({ quote: 'q', note: 'n' })).toBe('q\n\nn');
  expect(asText({ quote: '', note: 'n' })).toBe('n');
});
