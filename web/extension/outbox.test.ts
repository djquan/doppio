import { expect, it } from 'vitest';
import type { Edit, PageHighlight } from './messages.ts';
import { advance } from './outbox.ts';

const sent: Edit = {
  slot: 'slot', revision: 1, id: 'first', at: 10, quote: 'the words', around: null, color: 'green',
  colorAt: 10, previousColor: null, note: 'train', from: '', remove: false,
};
const stored: PageHighlight = { id: 'replacement', quote: sent.quote, around: null, color: 'pink', note: 'home\n\ntrain' };

it('keeps a newer note and color when a replacement highlight comes back', () => {
  const edit: Edit = { ...sent, revision: 2, note: 'at the station', color: 'yellow', colorAt: 11 };
  advance(edit, sent, stored);
  expect(edit).toEqual({
    ...sent, revision: 2, id: 'replacement', previousColor: 'pink', color: 'yellow', colorAt: 11,
    note: 'at the station', from: 'train',
  });
});

it('keeps an explicit erasure separate from a remote contribution', () => {
  const edit = { ...sent, revision: 2, note: '' };
  advance(edit, sent, stored);
  expect(edit.note).toBe('');
  expect(edit.from).toBe('train');
  expect(edit.color).toBe('pink');
});

it('carries a pending deletion forward to the replacement without replaying the old note', () => {
  const edit = { ...sent, revision: 2, remove: true };
  advance(edit, sent, stored);
  expect(edit).toMatchObject({ id: 'replacement', note: stored.note, from: stored.note, remove: true });
});
