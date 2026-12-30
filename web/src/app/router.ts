import { COLORS, type SearchScope } from '../api/types.ts';
import type { HighlightFilter } from '../lib/highlight-filters.ts';
import { store } from '../lib/store.ts';

export type Place = 'inbox' | 'later' | 'archive';
export type SettingsTab = 'feeds' | 'newsletters' | 'account' | 'reading';

export type Route =
  | { name: 'login' }
  | { name: 'setup' }
  | { name: 'join'; code: string }
  | { name: 'list'; place: Place }
  /** One feed, one folder or all of them, and the unseen articles unless `seen` is set. */
  | { name: 'feed'; sub?: string; folder?: string; seen?: true }
  | { name: 'read'; id: string; highlight?: string }
  | ({ name: 'highlights' } & HighlightFilter)
  | { name: 'review' }
  | { name: 'search'; q: string; scope?: SearchScope }
  | { name: 'settings'; tab: SettingsTab };

const PLACES: Place[] = ['inbox', 'later', 'archive'];
const TABS: SettingsTab[] = ['feeds', 'newsletters', 'account', 'reading'];

/** A hash typed or cut off by hand may hold a stray `%`. */
function decoded(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

export function parseRoute(hash: string): Route {
  const raw = hash.replace(/^#/, '');
  const [pathPart = '', query = ''] = raw.split('?', 2) as [string, string?];
  const q = new URLSearchParams(query);
  const seg = pathPart.split('/').filter(Boolean).map(decoded);
  const [a, b] = seg;
  if (!a) return { name: 'list', place: 'inbox' };
  if (PLACES.includes(a as Place)) return { name: 'list', place: a as Place };
  switch (a) {
    case 'login':
      return { name: 'login' };
    case 'setup':
      return { name: 'setup' };
    case 'join':
      return { name: 'join', code: b ?? '' };
    case 'feed':
      return { name: 'feed', sub: b, folder: b ? undefined : (q.get('folder') ?? undefined), seen: q.get('tab') === 'seen' || undefined };
    case 'read':
      return b ? { name: 'read', id: b, highlight: q.get('h') ?? undefined } : { name: 'list', place: 'inbox' };
    case 'highlights':
      return {
        name: 'highlights',
        tag: q.get('tag') || undefined,
        words: q.get('q') || undefined,
        publication: q.get('publication') || undefined,
        color: COLORS.find((c) => c === q.get('color')),
        date: (['week', 'month', 'year'] as const).find((d) => d === q.get('date')),
      };
    case 'review':
      return { name: 'review' };
    case 'search': {
      const scope = q.get('scope');
      return { name: 'search', q: q.get('q') ?? '', scope: scope === 'articles' || scope === 'highlights' ? scope : undefined };
    }
    case 'settings':
      return { name: 'settings', tab: TABS.includes(b as SettingsTab) ? (b as SettingsTab) : 'feeds' };
  }
  return { name: 'list', place: 'inbox' };
}

export function hrefFor(route: Route): string {
  const enc = encodeURIComponent;
  switch (route.name) {
    case 'login':
      return '#/login';
    case 'setup':
      return '#/setup';
    case 'join':
      return route.code ? `#/join/${enc(route.code)}` : '#/join';
    case 'list':
      return `#/${route.place}`;
    case 'feed': {
      const query = [route.folder && `folder=${enc(route.folder)}`, route.seen && 'tab=seen'].filter(Boolean).join('&');
      return `#/feed${route.sub ? `/${enc(route.sub)}` : ''}${query && `?${query}`}`;
    }
    case 'read':
      return `#/read/${enc(route.id)}${route.highlight ? `?h=${enc(route.highlight)}` : ''}`;
    case 'highlights': {
      const query = [route.tag && `tag=${enc(route.tag)}`, route.words && `q=${enc(route.words)}`,
        route.publication && `publication=${enc(route.publication)}`, route.color && `color=${route.color}`,
        route.date && `date=${route.date}`].filter(Boolean).join('&');
      return `#/highlights${query && `?${query}`}`;
    }
    case 'review':
      return '#/review';
    case 'search': {
      const query = [route.q && `q=${enc(route.q)}`, route.scope && `scope=${route.scope}`].filter(Boolean).join('&');
      return `#/search${query && `?${query}`}`;
    }
    case 'settings':
      return `#/settings/${route.tab}`;
  }
}

export const route = store<Route>(parseRoute(typeof location === 'undefined' ? '' : location.hash));

/** What a history entry remembers, also after a reload. */
interface Entry {
  /** How many screens lie behind this one. */
  depth: number;
  /** The list on this screen, or the one its article was opened from. */
  list?: string;
  /** The search, the highlights or the review that an article was opened from. */
  from?: string;
}
const entry = () => history.state as Entry | null;

let depth = 0;
let again = false;
export const canGoBack = () => depth > 0;
export const listHere = () => entry()?.list;
export function setListHere(list: string): void {
  // During Back or Forward the old list can finish loading before hashchange reaches the router.
  if (location.hash !== hrefFor(route.get())) return;
  if (listHere() !== list) history.replaceState({ ...entry(), depth, list } satisfies Entry, '');
}
export const cameFrom = () => entry()?.from;
/** One name per place in the history, and whether the person was there before. */
export const spot = () => ({ name: `${depth} ${location.hash}`, again });

function arrive(first = false): void {
  const known = entry();
  const to = parseRoute(location.hash);
  // One address per screen, so that a link to the screen on show does not add another entry.
  const href = hrefFor(to);
  const last = route.get();
  const from = to.name === 'read' && !first && ['search', 'highlights', 'review'].includes(last.name) ? hrefFor(last) : undefined;
  again = !!known;
  depth = known?.depth ?? (first ? 0 : depth + 1);
  if (!known || location.hash !== href) history.replaceState({ from, ...known, depth } satisfies Entry, '', href);
  route.set(to);
}

export function go(href: string, opts: { replace?: boolean } = {}): void {
  const target = href.startsWith('#') ? href : `#${href}`;
  if (location.hash === target) return;
  if (opts.replace) history.replaceState(history.state, '', target);
  else location.hash = target;
  arrive();
}

export function startRouter(): () => void {
  const on = () => arrive();
  addEventListener('hashchange', on);
  arrive(true);
  return () => removeEventListener('hashchange', on);
}
