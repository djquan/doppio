import type { Highlight } from '../api/types.ts';
import { siteOf } from '../lib/format.ts';
import { matchesHighlight, normalized, type HighlightFilter } from '../lib/highlight-filters.ts';
import type { Db } from './db.ts';
import { highlightsAndArticles } from './queries.ts';

/** The list and export use the same snapshot rules. A publication can match beyond the first page. */
export async function highlightView(db: Db, filter: HighlightFilter, capacity: number, start: number) {
  const publication = normalized(filter.publication?.trim() ?? '');
  const matches = matchesHighlight(filter, start);
  let filtered: Highlight[] = [];
  function* heads(all: Highlight[]) {
    filtered = all.filter(matches);
    const seen = new Set<string>();
    for (const h of filtered) {
      if (seen.has(h.document_id)) continue;
      seen.add(h.document_id);
      yield h;
      if (!publication && seen.size >= capacity) return;
    }
  }
  const { highlights, docs, sources } = await highlightsAndArticles(db, heads, !!publication);
  if (publication) {
    for (const [id, doc] of docs) {
      const feed = doc.subscription_id && sources.get(doc.subscription_id);
      if (![feed, siteOf(doc), doc.author].some((s) => s && normalized(s).includes(publication))) docs.delete(id);
    }
    filtered = filtered.filter((h) => docs.has(h.document_id));
  }
  return { highlights, filtered, docs, capacity };
}
