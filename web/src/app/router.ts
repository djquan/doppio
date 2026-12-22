import { store } from '../lib/store.ts';

export type Place = 'inbox' | 'later' | 'archive';
export type SettingsTab = 'feeds' | 'account' | 'reading';

export type Route =
  | { name: 'login' }
  | { name: 'setup' }
  | { name: 'join'; code: string }
  | { name: 'list'; place: Place }
  | { name: 'feed'; sub?: string }
  | { name: 'read'; id: string; highlight?: string }
  | { name: 'highlights'; tag?: string }
  | { name: 'search'; q: string }
  | { name: 'settings'; tab: SettingsTab };

const PLACES: Place[] = ['inbox', 'later', 'archive'];
const TABS: SettingsTab[] = ['feeds', 'account', 'reading'];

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
      return { name: 'feed', sub: b };
    case 'read':
      return b ? { name: 'read', id: b, highlight: q.get('h') ?? undefined } : { name: 'list', place: 'inbox' };
    case 'highlights':
      return { name: 'highlights', tag: q.get('tag') ?? undefined };
    case 'search':
      return { name: 'search', q: q.get('q') ?? '' };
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
    case 'feed':
      return route.sub ? `#/feed/${enc(route.sub)}` : '#/feed';
    case 'read':
      return `#/read/${enc(route.id)}${route.highlight ? `?h=${enc(route.highlight)}` : ''}`;
    case 'highlights':
      return route.tag ? `#/highlights?tag=${enc(route.tag)}` : '#/highlights';
    case 'search':
      return route.q ? `#/search?q=${enc(route.q)}` : '#/search';
    case 'settings':
      return `#/settings/${route.tab}`;
  }
}

export const route = store<Route>(parseRoute(typeof location === 'undefined' ? '' : location.hash));

/** How many screens the person has opened in this tab, so "back" knows whether there is somewhere to go. */
let opened = 0;
export const canGoBack = () => opened > 0;

export function go(href: string, opts: { replace?: boolean } = {}): void {
  const target = href.startsWith('#') ? href : `#${href}`;
  if (location.hash === target) return;
  if (opts.replace) history.replaceState(null, '', target);
  else {
    opened += 1;
    location.hash = target;
  }
  route.set(parseRoute(location.hash));
}

export function startRouter(): () => void {
  const on = () => route.set(parseRoute(location.hash));
  addEventListener('hashchange', on);
  on();
  return () => removeEventListener('hashchange', on);
}
