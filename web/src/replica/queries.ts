import type { Document, Highlight, Location, SearchHit, SearchScope, Subscription } from '../api/types.ts';
import { fromKindle } from '../lib/highlight.ts';
import { scanLocal } from '../lib/search.ts';
import { emptyCounts, type Counts } from './counts.ts';
import { currentId, RECENT_DOCUMENTS, type Db, type RecentDocuments } from './db.ts';
import type { Replica } from './replica.ts';

const locationRange = (location: Location) => IDBKeyRange.bound([location, -Infinity], [location, Infinity]);

const newestFirst = (a: Document, b: Document) => b.sort_at - a.sort_at || indexedDB.cmp(b.id, a.id);

/** One open list. Read the changed IDs and the rows in the same snapshot, even across tabs. */
export function locationReader() {
  let last: { owner: Replica['bus']; location: Location; total: number; rows: Document[] } | undefined;
  return async (r: Replica, location: Location): Promise<Document[]> => {
    const tx = r.db.transaction(['documents', 'meta']);
    const docs = tx.objectStore('documents');
    const recent = (await tx.objectStore('meta').get(RECENT_DOCUMENTS)) as RecentDocuments | undefined;
    const previous = last?.owner === r.bus && last.location === location ? last : undefined;
    const total = recent?.total ?? 0;
    const count = total - (previous?.total ?? 0);
    let rows: Document[];
    if (previous && recent && count >= 0 && count <= recent.ids.length) {
      if (!count) return previous.rows;
      const ids = new Set(recent.ids.slice(-count));
      const changed = await Promise.all([...ids].map((id) => docs.get(id)));
      rows = previous.rows.filter((d) => !ids.has(d.id));
      for (const doc of changed) if (doc?.location === location && !fromKindle(doc)) rows.push(doc);
      rows.sort(newestFirst);
    } else {
      const all = await docs.index('by-location').getAll(locationRange(location));
      rows = all.reverse().filter((d) => !fromKindle(d));
    }
    last = { owner: r.bus, location, total, rows };
    return rows;
  };
}

/** Use one snapshot so an article moving between lists cannot occupy two places in the budget. */
export async function wantedOffline(db: Db, budget: number): Promise<Document[]> {
  const tx = db.transaction(['documents', 'counts']);
  const index = tx.objectStore('documents').index('by-location');
  const first = async (location: Location, limit: number): Promise<Document[]> => {
    const range = locationRange(location);
    const readable = (d: Document) => d.content_state !== 'none' && (location !== 'feed' || !d.seen);
    const found: Document[] = [];
    let scanned = 0;
    for (let at = await index.openCursor(range, 'prev'); at; at = await at.continue()) {
      if (readable(at.value)) found.push(at.value);
      if (found.length >= limit) break;
      // For a long run of seen items, one bulk read costs less than thousands of cursor round trips.
      if (++scanned >= 2048) return (await index.getAll(range)).reverse().filter(readable).slice(0, limit);
    }
    return found;
  };
  let wanted: Document[] = [];
  for (const location of ['later', 'inbox', 'feed'] as const) {
    let remaining = Math.floor(budget) - wanted.length;
    if (remaining <= 0) break;
    if (location === 'feed') {
      // The same snapshot tells us when there are no more unseen articles to find.
      const counts = await tx.objectStore('counts').get('unseen');
      if (counts) remaining = Math.min(remaining, counts.feed);
      if (remaining <= 0) break;
    }
    wanted = wanted.concat(await first(location, remaining));
  }
  return wanted;
}

const readArticles = (db: Db, ...also: 'highlights'[]) => db.transaction(['documents', 'meta', ...also]);
type ArticleRead = ReturnType<typeof readArticles>;

async function articleIn(tx: ArticleRead, id: string): Promise<Document | undefined> {
  const meta = tx.objectStore('meta');
  const documents = tx.objectStore('documents');
  // Queue both reads before yielding. Only a replaced id needs another round trip.
  const [real, doc] = await Promise.all([currentId((key) => meta.get(key), id), documents.get(id)]);
  return real === id ? doc : documents.get(real);
}

/** The document with this id, or the one that replaced it when a save found it already there. */
export const findDocument = (db: Db, id: string): Promise<Document | undefined> => articleIn(readArticles(db), id);

/** Preserve positions, including missing rows, so callers can match a replacement to the requested id. */
export function findDocuments(db: Db, ids: string[]): Promise<(Document | undefined)[]> {
  const tx = readArticles(db);
  return Promise.all(ids.map((id) => articleIn(tx, id)));
}

export const highlightsOf = async (db: Db, documentId: string): Promise<Highlight[]> =>
  (await db.getAllFromIndex('highlights', 'by-document', documentId)).sort((a, b) => a.highlighted_at - b.highlighted_at);

/** Read both sides in one transaction so a concurrent save cannot move a highlight away from its article. */
export async function highlightsAndArticles(db: Db): Promise<{ highlights: Highlight[]; docs: Map<string, Document> }> {
  const tx = readArticles(db, 'highlights');
  const highlights = (await tx.objectStore('highlights').index('by-time').getAll()).reverse();
  const ids = [...new Set(highlights.map((h) => h.document_id))];
  const articles = await Promise.all(ids.map((id) => articleIn(tx, id)));
  const docs = new Map<string, Document>();
  articles.forEach((d, i) => {
    if (d) docs.set(ids[i]!, d);
  });
  return { highlights, docs };
}

export const allSubscriptions = (db: Db): Promise<Subscription[]> => db.getAll('subscriptions');

export async function searchLocal(db: Db, query: string, scope: SearchScope | undefined, current: () => boolean): Promise<SearchHit[]> {
  const documents = scope === 'highlights' ? [] : batches(db, 'documents', current);
  const highlights = scope === 'articles' ? [] : batches(db, 'highlights', current);
  const hits = await scanLocal(documents, highlights, query);
  if (!current()) return [];
  const ids = [...new Set(hits.flatMap((hit) => hit.type === 'highlight' ? [hit.highlight.document_id] : []))];
  const docs = ids.length ? await findDocuments(db, ids) : [];
  const titles = new Map(ids.map((id, i) => [id, docs[i]?.title ?? '']));
  return hits.map((hit) => hit.type === 'document' ? hit : { ...hit, document_title: titles.get(hit.highlight.document_id) ?? '' });
}

/** Short reads give the article and local edits a turn while scanning a large library. */
export async function* batches<S extends 'documents' | 'highlights'>(db: Db, store: S, current: () => boolean) {
  // Common terms can fill all 40 results on the first read.
  let size = 64;
  let after: IDBKeyRange | undefined;
  while (current()) {
    const rows = await db.getAll(store, after, size);
    if (!rows.length || !current()) return;
    yield rows;
    if (rows.length < size) return;
    size = 512;
    after = IDBKeyRange.lowerBound(rows[rows.length - 1]!.id, true);
  }
}

export async function unseenCounts(db: Db): Promise<Counts> {
  return (await db.get('counts', 'unseen')) ?? emptyCounts();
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
