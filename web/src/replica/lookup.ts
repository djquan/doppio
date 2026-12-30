import type { Document } from '../api/types.ts';
import { inProgress } from '../lib/filters.ts';
import { pageKey } from '../lib/page-key.ts';

export interface Lookup {
  page?: string;
  download?: [number, number];
  reading?: number;
}

function priority(doc: Document): number {
  if (doc.content_state === 'none') return 0;
  if (doc.location === 'later') return 3;
  if (doc.location === 'inbox') return 2;
  if (doc.location === 'feed' && !doc.seen) return 1;
  return 0;
}

/** Newest first so one bounded getAllKeys reads the whole Continue reading list. */
function reading(doc: Document) {
  return doc.progress_at && doc.content_state !== 'none' && inProgress(doc) ? -doc.progress_at : undefined;
}

export function lookupChanged(before: Document | undefined, after: Document): boolean {
  return !before || before.url !== after.url || before.sort_at !== after.sort_at ||
    priority(before) !== priority(after) || reading(before) !== reading(after);
}

/** Missing properties stay out of the corresponding IndexedDB indexes. */
export function lookupFor(doc: Document): Lookup {
  const row: Lookup = {};
  if (doc.url) row.page = pageKey(doc.url);
  const rank = priority(doc);
  if (rank) row.download = [rank, doc.sort_at];
  const when = reading(doc);
  if (when !== undefined) row.reading = when;
  return row;
}
