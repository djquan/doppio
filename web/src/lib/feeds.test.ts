import { describe, expect, it } from 'vitest';
import type { Subscription } from '../api/types.ts';
import { byFolder, foldersOf } from './feeds.ts';

const feed = (title: string, folder: string | null): Subscription => ({
  id: title, feed_url: `https://${title}.example.org/feed`, site_url: null, title, folder, problem: null, created_at: 0,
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
