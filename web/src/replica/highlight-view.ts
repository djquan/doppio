import type { Highlight } from '../api/types.ts';
import { siteOf } from '../lib/format.ts';
import { matchesHighlight, normalized, type HighlightFilter } from '../lib/highlight-filters.ts';
import type { Db } from './db.ts';
import { highlightsAndArticles } from './queries.ts';

/** A tag used twice in one article alone does not lead anywhere else. */
export function sharedTags(marks: Highlight[]) {
  const first = new Map<string, string>();
  const shared = new Set<string>();
  for (const h of marks) {
    for (const tag of h.tags) {
      if (!first.has(tag)) first.set(tag, h.document_id);
      else if (first.get(tag) !== h.document_id) shared.add(tag);
    }
  }
  return shared;
}

interface Match {
  mark: Highlight;
  shared: string[];
}

/** Newest first on ties. The same article may have a stronger match further down. */
function related(marks: Highlight[], id: string): Match[] {
  const source = marks.find((h) => h.id === id);
  if (!source?.tags.length) return [];
  const tags = new Set(source.tags);
  const best: Match[] = [];
  for (const mark of marks) {
    if (mark.document_id === source.document_id || !mark.tags.length) continue;
    const shared = mark.tags.filter((tag) => tags.has(tag));
    if (!shared.length) continue;
    const existing = best.findIndex((m) => m.mark.document_id === mark.document_id);
    if (existing >= 0) {
      if (best[existing]!.shared.length >= shared.length) continue;
      best.splice(existing, 1);
    }
    const before = best.findIndex((m) => m.shared.length < shared.length);
    best.splice(before < 0 ? best.length : before, 0, { mark, shared });
    if (best.length > 5) best.pop();
  }
  return best;
}

export async function relatedView(db: Db, id: string) {
  let matches: Match[] = [];
  const { docs } = await highlightsAndArticles(db, (all) => {
    matches = related(all, id);
    return matches.map((m) => m.mark);
  });
  return matches.map(({ mark, shared }) => ({ mark, shared, title: docs.get(mark.document_id)?.title ?? 'Untitled' }));
}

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
