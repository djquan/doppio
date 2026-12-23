import type { Subscription } from '../api/types.ts';

/**
 * What to call a feed on screen. Sites like to say their name twice, as in "The Verge - Full RSS for
 * subscribers | The Verge", and once is enough.
 */
export function nameOf({ title }: Pick<Subscription, 'title'>): string {
  const parts = title.split(/\s+[-|:·\u2013\u2014]\s+/);
  return parts[0] && parts.length > 1 && parts[0] === parts.at(-1) ? parts[0] : title;
}

export const isNewsletter = ({ kind }: Pick<Subscription, 'kind'>): boolean => kind === 'newsletter';

/** Where its articles come from: the address of the feed, or of who sends the newsletter. */
export const addressOf = (s: Pick<Subscription, 'kind' | 'feed_url'>): string => (isNewsletter(s) ? s.feed_url.slice(s.feed_url.indexOf('/') + 1) : s.feed_url);

export interface FeedFolder {
  /** Null for the feeds without a folder, which come last. */
  name: string | null;
  feeds: Subscription[];
}

export function byFolder(subs: Subscription[]): FeedFolder[] {
  const folders = new Map<string | null, Subscription[]>();
  for (const s of [...subs].sort((a, b) => nameOf(a).localeCompare(nameOf(b)))) {
    const name = s.folder || null;
    folders.set(name, [...(folders.get(name) ?? []), s]);
  }
  return [...folders]
    .map(([name, feeds]) => ({ name, feeds }))
    .sort((a, b) => (a.name === null ? 1 : b.name === null ? -1 : a.name.localeCompare(b.name)));
}

export const foldersOf = (subs: Subscription[]): string[] => byFolder(subs).flatMap((f) => f.name ?? []);
