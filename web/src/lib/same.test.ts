import { expect, it } from 'vitest';
import { same } from './same.ts';

const highlight = { id: 'h', tags: ['a', 'b'], anchor: { start: 1, end: 2 }, position: null };

it('compares by value and not by the order of keys', () => {
  expect(same(highlight, { position: null, anchor: { end: 2, start: 1 }, tags: ['a', 'b'], id: 'h' })).toBe(true);
});

it.each([
  ['a value', { ...highlight, id: 'i' }],
  ['a nested value', { ...highlight, anchor: { start: 1, end: 3 } }],
  ['the order of a list', { ...highlight, tags: ['b', 'a'] }],
  ['the length of a list', { ...highlight, tags: ['a'] }],
  ['nothing in the place of something', { ...highlight, anchor: null }],
  ['a field more', { ...highlight, extra: undefined }],
  ['another field', { id: 'h', tags: ['a', 'b'], anchor: { start: 1, end: 2 }, place: null }],
  ['nothing at all', undefined],
])('sees %s that differs', (_, other) => {
  expect(same(highlight, other)).toBe(false);
  expect(same(other, highlight)).toBe(false);
});

it('tells an empty list from an empty object', () => {
  expect(same([], {})).toBe(false);
});
