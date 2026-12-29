import type { Document } from '../api/types.ts';

export interface Counts {
  inbox: number;
  later: number;
  feed: number;
  bySubscription: Record<string, number>;
}

export const emptyCounts = (): Counts => ({ inbox: 0, later: 0, feed: 0, bySubscription: {} });

/** Apply the same rule to existing documents during upgrade and to both sides of every edit. */
export function countDocument(counts: Counts, doc: Document, delta: 1 | -1): void {
  if (doc.seen || doc.content_state === 'none' || doc.location === 'archive') return;
  counts[doc.location] += delta;
  const id = doc.subscription_id;
  if (doc.location === 'feed' && id) {
    const feeds = counts.bySubscription;
    const next = (feeds[id] ?? 0) + delta;
    if (next) feeds[id] = next;
    else delete feeds[id];
  }
}
