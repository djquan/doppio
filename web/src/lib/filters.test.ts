import { expect, it } from 'vitest';
import { makeDoc } from '../testing/factories.ts';
import { describeFilter, emptyFilter, inProgress, isFilter, matchesFilter } from './filters.ts';

it('combines title, tags, author and publication even when offline', () => {
  const match = matchesFilter({ ...emptyFilter, words: 'cafe Harbour anna', publication: 'ÉCHO' });
  const doc = makeDoc({ title: 'Le Café', tags: ['harbour'], author: 'Anna', site_name: 'Echo' });
  expect(match(doc)).toBe(true);
  expect(match({ ...doc, tags: [] })).toBe(false);
  expect(match({ ...doc, site_name: 'Town' })).toBe(false);
  expect(match({ ...doc, site_name: null, url: 'https://echo.example.org' })).toBe(true);
});

it('uses the displayed time estimate and leaves unmeasured articles out of length filters', () => {
  for (const duration of ['short', 'medium', 'long'] as const) {
    const matches = matchesFilter({ ...emptyFilter, duration });
    expect(matches(makeDoc({ word_count: 0 }))).toBe(false);
    for (const [words, bucket] of [[1, 'short'], [1264, 'short'], [1265, 'medium'], [3564, 'medium'], [3565, 'long']] as const) {
      expect(matches(makeDoc({ word_count: words }))).toBe(bucket === duration);
    }
  }
});

it('checks the publication date before falling back to the list date and treats the cutoff as inclusive', () => {
  const now = 2_000_000_000_000;
  const week = now - 7 * 86_400_000;
  const matches = matchesFilter({ ...emptyFilter, date: 'week', kind: 'pdf' }, now);
  const doc = makeDoc({ kind: 'pdf', published_at: null, sort_at: now });
  expect(matches(doc)).toBe(true);
  expect(matches({ ...doc, published_at: week })).toBe(true);
  expect(matches({ ...doc, published_at: week - 1 })).toBe(false);
  expect(matches({ ...doc, kind: 'book' })).toBe(false);
});

it('shows in-progress articles at the same thresholds as their progress bars', () => {
  const filter = { ...emptyFilter, unfinished: true };
  const matches = matchesFilter(filter);
  expect(describeFilter(filter)).toBe('In progress');
  expect(describeFilter(emptyFilter)).toBe('');
  for (const progress of [0, 0.02, 0.03, 0.5, 0.96, 0.97, 1]) {
    const doc = makeDoc({ progress });
    expect(inProgress(doc)).toBe(progress > 0.02 && progress < 0.97);
    expect(matches(doc)).toBe(inProgress(doc));
  }
});

it('keeps early passages and every unfinished page of a book or PDF', () => {
  const matches = matchesFilter({ ...emptyFilter, unfinished: true });
  for (const kind of ['book', 'pdf'] as const) {
    for (const progress of [0, 0.001, 0.02, 0.97, 0.999, 1]) {
      expect(matches(makeDoc({ kind, progress }))).toBe(progress > 0 && progress < 1);
    }
  }
  const passage = makeDoc({ progress: 0.01, reading_position: { content_id: 1, offset: 200 } });
  expect(matches(passage)).toBe(true);
  expect(matches({ ...passage, progress: 0 })).toBe(false);
  expect(matches({ ...passage, progress: 0.99 })).toBe(false);
});

it('includes only the current text of a download and accepts older saved filters', () => {
  const filter = { ...emptyFilter, downloaded: true };
  const matches = matchesFilter(filter);
  const doc = makeDoc({ content_id: 5 });
  expect(describeFilter(filter)).toBe('Downloaded text');
  expect(matches(doc)).toBe(false);
  expect(matches(doc, new Map([[doc.id, 4]]))).toBe(false);
  expect(matches(doc, new Map([[doc.id, 5]]))).toBe(true);
  expect(matches({ ...doc, kind: 'pdf', word_count: 0 }, new Map([[doc.id, 5]]))).toBe(false);
  const old = { ...emptyFilter };
  delete old.downloaded;
  expect(isFilter(old)).toBe(true);
  expect(matchesFilter(old)(doc)).toBe(true);
  expect(isFilter({ ...filter, downloaded: 'no' })).toBe(false);
});

it('does not load an unknown filter option from a saved view', () => {
  expect(isFilter(emptyFilter)).toBe(true);
  for (const bad of [null, {}, { ...emptyFilter, date: 'never' }, { ...emptyFilter, kind: '__proto__' }, { ...emptyFilter, words: 7 }]) {
    expect(isFilter(bad)).toBe(false);
  }
});
