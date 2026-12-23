import { describe, expect, it } from 'vitest';
import type { Subscription } from '../api/types.ts';
import { addressOf, byFolder, foldersOf, nameOf } from './feeds.ts';

const feed = (title: string, folder: string | null): Subscription => ({
  id: title, kind: 'feed', feed_url: `https://${title}.example.org/feed`, site_url: null, title, folder, problem: null, created_at: 0,
});

describe('feeds by folder', () => {
  const subs = [feed('Zebra', 'News'), feed('Pour', null), feed('Apple', 'News'), feed('Dovetail', 'Making'), feed('Blank', '')];
  it('sorts folders and feeds by name, with feeds outside a folder last', () => {
    expect(byFolder(subs).map((f) => [f.name, f.feeds.map((s) => s.title)])).toEqual([
      ['Making', ['Dovetail']],
      ['News', ['Apple', 'Zebra']],
      [null, ['Blank', 'Pour']],
    ]);
  });
  it('names only real folders', () => {
    expect(foldersOf(subs)).toEqual(['Making', 'News']);
    expect(foldersOf([])).toEqual([]);
  });
});

describe('the address of a feed', () => {
  it('is that of the sender for a newsletter', () => {
    expect(addressOf({ kind: 'newsletter', feed_url: 'mail:7/odd/name@example.org' })).toBe('odd/name@example.org');
    expect(addressOf({ kind: 'feed', feed_url: 'https://example.org/feed' })).toBe('https://example.org/feed');
  });
});

describe('the name of a feed', () => {
  it.each([
    ['The Verge - Full RSS for subscribers | The Verge', 'The Verge'],
    ['Pour \u2013 all posts \u2013 Pour', 'Pour'],
    ['Pour | Pour', 'Pour'],
  ])('is said once: %s', (title, name) => expect(nameOf({ title })).toBe(name));
  it.each(['Bench Notes', 'Pour - Coffee | Water', 'Rock-and-roll', 'A - B', '', ' | '])('is left alone otherwise: %s', (title) =>
    expect(nameOf({ title })).toBe(title),
  );
});
