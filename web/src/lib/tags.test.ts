import { expect, it } from 'vitest';
import { applyTags, tagPatch } from './tags.ts';

it('rebases an offline change without removing a new tag or restoring a removed one', () => {
  const change = tagPatch({ before: ['old', 'removed'], tags: ['removed', 'train'] });
  expect(applyTags(['old', 'desk'], change)).toEqual(['desk', 'train']);
  expect(applyTags(['desk', 'train'], change)).toEqual(['desk', 'train']);
});

it('preserves the behavior of unsent edits made before tag merging', () => {
  expect(applyTags(['desk'], { tags: ['train'] })).toEqual(['train']);
  expect(applyTags(['desk'], { tags: [] })).toEqual([]);
  expect(applyTags(['desk'], {})).toEqual(['desk']);
});
