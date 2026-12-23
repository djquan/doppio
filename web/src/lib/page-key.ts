const TRACKING = new Set(['fbclid', 'gclid', 'dclid', 'msclkid', 'yclid', 'twclid', 'igshid', 'mc_cid', 'mc_eid', '_hsenc', '_hsmi', 'mkt_tok', 'vero_id']);

/** A site routes by a fragment such as `#/notes/7` or `#!notes`, so each of those is a page of its own. */
const isRoute = (hash: string) => (hash.includes('/') || hash.startsWith('#!')) && !hash.includes(':~:');

/** Two addresses with the same key are one page. The server's rule is in fetch/normalize.rs. */
export function pageKey(address: string): string {
  if (!URL.canParse(address)) return address;
  const url = new URL(address);
  if (!isRoute(url.hash)) url.hash = '';
  const names = [...url.searchParams.keys()].filter((k) => k.toLowerCase().startsWith('utm_') || TRACKING.has(k.toLowerCase()));
  for (const name of names) url.searchParams.delete(name);
  return url.href;
}
