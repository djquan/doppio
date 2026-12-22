import type { Document, Highlight, Location, Subscription } from '../api/types.ts';
import { replacementOf, type Db } from './db.ts';

export async function listByLocation(db: Db, location: Location): Promise<Document[]> {
  const range = IDBKeyRange.bound([location, 0], [location, Number.MAX_SAFE_INTEGER]);
  const out: Document[] = [];
  let cur = await db.transaction('documents').store.index('by-location').openCursor(range, 'prev');
  while (cur) {
    out.push(cur.value);
    cur = await cur.continue();
  }
  return out;
}

export async function listBySubscription(db: Db, subscriptionId: string): Promise<Document[]> {
  const range = IDBKeyRange.bound([subscriptionId, 0], [subscriptionId, Number.MAX_SAFE_INTEGER]);
  const out: Document[] = [];
  let cur = await db.transaction('documents').store.index('by-subscription').openCursor(range, 'prev');
  while (cur) {
    out.push(cur.value);
    cur = await cur.continue();
  }
  return out;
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
  let cur = await db.transaction('documents').store.openCursor();
  while (cur) {
    const d = cur.value;
    if (!d.seen && d.kind !== 'book') {
      if (d.location === 'inbox') counts.inbox++;
      else if (d.location === 'later') counts.later++;
      else if (d.location === 'feed') {
        counts.feed++;
        if (d.subscription_id) counts.bySubscription[d.subscription_id] = (counts.bySubscription[d.subscription_id] ?? 0) + 1;
      }
    }
    cur = await cur.continue();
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

export const outboxSize = (db: Db): Promise<number> => db.count('outbox');
