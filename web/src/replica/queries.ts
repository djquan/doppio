import type { Document, Highlight, Location, Subscription } from '../api/types.ts';
import { fromKindle } from '../lib/highlight.ts';
import { replacementOf, type Db } from './db.ts';

/** What there is to read at a place. A book from Kindle has no text, and is among the highlights. */
export async function listByLocation(db: Db, location: Location): Promise<Document[]> {
  const range = IDBKeyRange.bound([location, 0], [location, Number.MAX_SAFE_INTEGER]);
  return (await db.getAllFromIndex('documents', 'by-location', range)).reverse().filter((d) => !fromKindle(d));
}

/** The document with this id, or the one that replaced it when a save found it already there. */
export const findDocument = (db: Db, id: string): Promise<Document | undefined> =>
  replacementOf(db, id).then((real) => db.get('documents', real));
export const findDocuments = async (db: Db, ids: string[]): Promise<Document[]> =>
  (await Promise.all(ids.map((id) => findDocument(db, id)))).filter((d): d is Document => !!d);

export const highlightsOf = async (db: Db, documentId: string): Promise<Highlight[]> =>
  (await db.getAllFromIndex('highlights', 'by-document', documentId)).sort((a, b) => a.highlighted_at - b.highlighted_at);

export async function allHighlights(db: Db): Promise<Highlight[]> {
  return (await db.getAllFromIndex('highlights', 'by-time')).reverse();
}

/** Every highlight, the newest first, and the articles they are in by id. */
export async function highlightsAndArticles(db: Db): Promise<{ highlights: Highlight[]; docs: Map<string, Document> }> {
  const highlights = await allHighlights(db);
  const docs = await findDocuments(db, [...new Set(highlights.map((h) => h.document_id))]);
  return { highlights, docs: new Map(docs.map((d) => [d.id, d])) };
}

export const allSubscriptions = (db: Db): Promise<Subscription[]> => db.getAll('subscriptions');

export interface Counts {
  inbox: number;
  later: number;
  feed: number;
  bySubscription: Record<string, number>;
}

/** Unseen documents per place, counted from the replica. */
export async function unseenCounts(db: Db): Promise<Counts> {
  const counts: Counts = { inbox: 0, later: 0, feed: 0, bySubscription: {} };
  for (const d of await db.getAll('documents')) {
    if (d.seen || d.content_state === 'none') continue;
    if (d.location === 'inbox') counts.inbox++;
    else if (d.location === 'later') counts.later++;
    else if (d.location === 'feed') {
      counts.feed++;
      if (d.subscription_id) counts.bySubscription[d.subscription_id] = (counts.bySubscription[d.subscription_id] ?? 0) + 1;
    }
  }
  return counts;
}

export async function allTags(db: Db): Promise<string[]> {
  const tags = new Set<string>();
  for (const h of await db.getAll('highlights')) for (const t of h.tags) tags.add(t);
  return [...tags].sort((a, b) => a.localeCompare(b));
}

export async function allDocumentTags(db: Db): Promise<string[]> {
  const tags = new Set<string>();
  for (const d of await db.getAll('documents')) for (const t of d.tags) tags.add(t);
  return [...tags].sort((a, b) => a.localeCompare(b));
}
