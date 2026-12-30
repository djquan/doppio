import type { Document, Highlight, Location, SearchHit, SearchScope, Subscription } from '../api/types.ts';
import { inProgress } from '../lib/filters.ts';
import { fromKindle } from '../lib/highlight.ts';
import { scanLocal } from '../lib/search.ts';
import { scanPage } from '../lib/scan.ts';
import { emptyCounts, type Counts } from './counts.ts';
import { currentId, RECENT_DOCUMENTS, replacedBy, type Db, type RecentDocuments } from './db.ts';
import { cachedImages, hasCachedImage, imageKey } from './images.ts';
import type { Replica } from './replica.ts';

const locationRange = (location: Location) => IDBKeyRange.bound([location, -Infinity], [location, Infinity]);

const newestFirst = (a: Document, b: Document) => b.sort_at - a.sort_at || indexedDB.cmp(b.id, a.id);
const CONTINUE_LIMIT = 5;

interface ListSnapshot {
  total: number;
  rows: Document[];
}

// Only metadata survives a visit. A larger list still gets incremental updates while open.
const KEPT_ROWS = 16_384;
const snapshots = new WeakMap<Replica['bus'], Map<Location, ListSnapshot>>();

function rememberList(owner: Replica['bus'], location: Location, snapshot: ListSnapshot) {
  const lists = snapshots.get(owner) ?? new Map<Location, ListSnapshot>();
  lists.delete(location);
  if (snapshot.rows.length > KEPT_ROWS) return;
  let room = KEPT_ROWS - snapshot.rows.length;
  for (const list of lists.values()) room -= list.rows.length;
  for (const [key, list] of lists) {
    if (room >= 0) break;
    lists.delete(key);
    room += list.rows.length;
  }
  lists.set(location, snapshot);
  snapshots.set(owner, lists);
}

/** One open list. Read the changed IDs and the rows in the same snapshot, even across tabs. */
export function locationReader() {
  let last: { owner: Replica['bus']; location: Location; snapshot: ListSnapshot } | undefined;
  return async (r: Replica, location: Location): Promise<Document[]> => {
    const tx = r.db.transaction(['documents', 'meta']);
    const docs = tx.objectStore('documents');
    const recent = (await tx.objectStore('meta').get(RECENT_DOCUMENTS)) as RecentDocuments | undefined;
    const previous = last?.owner === r.bus && last.location === location ? last.snapshot : snapshots.get(r.bus)?.get(location);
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
    const snapshot = { total, rows };
    last = { owner: r.bus, location, snapshot };
    if (recent) rememberList(r.bus, location, snapshot);
    return rows;
  };
}

/** Use one snapshot so an article moving between lists cannot occupy two places in the budget. */
export async function wantedOffline(db: Db, budget: number) {
  const limit = Math.max(0, Math.floor(budget));
  const tx = db.transaction(['documents', 'lookup', 'pins']);
  const docs = tx.objectStore('documents');
  const lookup = tx.objectStore('lookup');
  const index = lookup.index('by-download');
  const [pinned, recent] = await Promise.all([
    tx.objectStore('pins').getAllKeys(),
    limit ? lookup.index('by-reading').getAllKeys(null, CONTINUE_LIMIT) : [],
  ]);
  const chosen = new Set(pinned);
  const capacity = pinned.length + limit;
  for (const id of recent) {
    chosen.add(id);
    if (chosen.size === capacity) break;
  }
  // A small library fits in one request. For a longer list walk back from the newest Later item.
  const keys = chosen.size < capacity ? await index.getAllKeys(null, 513) : [];
  if (keys.length <= 512) {
    for (const id of keys.reverse()) {
      chosen.add(id);
      if (chosen.size === capacity) break;
    }
  } else {
    for (let at = await index.openKeyCursor(null, 'prev'); at; at = await at.continue()) {
      chosen.add(at.primaryKey);
      if (chosen.size === capacity) break;
    }
  }
  const documents = (await Promise.all([...chosen].map((id) => docs.get(id)))).filter((doc) => doc !== undefined);
  const resuming = new Set<string>(recent);
  const scans = documents.filter((doc) => doc.kind === 'pdf' && !doc.word_count && resuming.has(doc.id));
  return { documents, scans };
}

type ReadingItem = Document & { scan?: { page: number; count: number; saved: boolean } };

async function withScanPages(rows: Document[], scans: Map<string, string[]>): Promise<ReadingItem[]> {
  if (!scans.size) return rows;
  return Promise.all(rows.map(async (doc) => {
    const pages = scans.get(doc.id);
    if (!pages) return doc;
    const index = scanPage(doc.progress, pages.length);
    const url = pages[index];
    const saved = url ? await hasCachedImage(url) : false;
    return { ...doc, scan: { page: index + 1, count: pages.length, saved } };
  }));
}

export async function continueReading(db: Db, current = () => true): Promise<ReadingItem[]> {
  const scans = new Map<string, string[]>();
  const tx = db.transaction(['contentInfo', 'documents', 'lookup']);
  const info = tx.objectStore('contentInfo');
  const opened = info.index('by-opened');
  const docs = tx.objectStore('documents');
  const recent = await tx.objectStore('lookup').index('by-reading').getAllKeys(null, CONTINUE_LIMIT);
  async function downloaded(id: string) {
    const doc = await docs.get(id);
    if (!doc || doc.content_state === 'none' || !inProgress(doc)) return;
    const local = await info.get(id);
    if (!local || local.content_id !== doc.content_id) return;
    if (doc.kind === 'pdf' && !doc.word_count) scans.set(id, local.page_images);
    return doc;
  }
  const copies = await Promise.all(recent.map(downloaded));
  const rows = copies.filter((doc) => doc !== undefined);
  if (rows.length === CONTINUE_LIMIT) return withScanPages(rows, scans);
  // Older clients only recorded a local opening time. Fill unused places from those downloads.
  const ids = (await opened.getAllKeys(IDBKeyRange.lowerBound(0, true))).reverse().filter((id) => !recent.includes(id));
  // Start with just enough to fill the list. Long runs of finished articles can be read together.
  for (let i = 0; i < ids.length && current();) {
    const batch = ids.slice(i, i + (i < 8 ? CONTINUE_LIMIT - rows.length : 64));
    for (const doc of await Promise.all(batch.map(downloaded))) {
      if (doc) rows.push(doc);
      if (rows.length === CONTINUE_LIMIT) return withScanPages(rows, scans);
    }
    i += batch.length;
  }
  return withScanPages(rows, scans);
}

/** A saved list can still refer to the temporary ID of an article that now has a download. */
export async function downloadedOrder(db: Db, order: string[], open: string) {
  const tx = db.transaction(['contentInfo', 'meta']);
  const prefix = replacedBy('');
  const [ids, aliases] = await Promise.all([
    tx.objectStore('contentInfo').getAllKeys(),
    tx.objectStore('meta').getAllKeys(IDBKeyRange.bound(prefix, prefix + '\uffff')),
  ]);
  const candidates = new Set(ids);
  for (const alias of aliases) candidates.add(alias.slice(prefix.length));
  return order.filter((id) => id === open || candidates.has(id));
}

/** Read the versions for a whole list, or just the next candidates while reading. */
export async function downloadedVersions(db: Db, docs?: (Document | undefined)[]) {
  const info = db.transaction('contentInfo').store;
  const copies = docs ? await Promise.all(docs.map((d) => d && info.get(d.id))) : await info.getAll();
  const versions = new Map<string, number>();
  for (const copy of copies) if (copy) versions.set(copy.document_id, copy.content_id);
  return versions;
}

export async function offlineStatus(db: Db, current = () => true) {
  const tx = db.transaction(['pins', 'documents', 'contentInfo']);
  const info = tx.objectStore('contentInfo');
  const docs = tx.objectStore('documents');
  const bookmarks = tx.objectStore('pins');
  const [ids, kinds] = await Promise.all([bookmarks.getAllKeys(), bookmarks.getAll()]);
  const entries = [];
  for (let i = 0; i < ids.length && current(); i += 128) {
    const batch = ids.slice(i, i + 128);
    const pairs = await Promise.all(batch.map((id) => Promise.all([docs.get(id), info.get(id)])));
    for (const [j, [doc, copy]] of pairs.entries()) {
      if (!doc) continue;
      const saved = !!copy && copy.content_id === doc.content_id;
      const pages = typeof kinds[i + j] === 'object';
      const media = saved ? (pages ? copy.page_images : copy.images) : [];
      const scan = doc.kind === 'pdf' && !doc.word_count;
      entries.push({ id: doc.id, title: doc.title, missing: !copy, saved, pages, media, scan });
    }
  }
  const stored = await info.count();
  const have = entries.some((entry) => entry.media.length) ? await cachedImages() : new Set<string>();
  const pins = entries.map(({ id, title, missing, saved, pages, media, scan }) => {
    const count = media.filter((url) => have.has(imageKey(url))).length;
    const complete = count === media.length && (!pages || count > 0);
    let status = 'Text saved';
    if (!saved && !missing) status = 'Earlier copy saved';
    else if (pages && !media.length) status = 'Waiting for PDF pages';
    else if (!saved) status = 'Waiting for text';
    else if (pages) {
      const label = media.length === 1 ? 'PDF page' : 'PDF pages';
      status = complete ? (count === 1 ? 'PDF page saved' : `All ${count} PDF pages saved`) : `${count} of ${media.length} ${label} saved`;
    } else if (media.length) {
      const label = media.length === 1 ? 'image' : 'images';
      status = complete ? 'Text and images saved' : `Text saved. ${count} of ${media.length} ${label} saved`;
    }
    return { id, title, status, current: saved && (!scan || (pages && complete)), retry: saved && !complete };
  });
  return { stored, pins };
}

const readArticles = (db: Db, ...also: ('highlights' | 'subscriptions')[]) => db.transaction(['documents', 'meta', ...also]);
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

/** Read the selected titles in the same snapshot as the highlights, even during a duplicate save. */
export async function highlightsAndArticles(
  db: Db,
  articlesFor: (all: Highlight[]) => Iterable<Highlight> = (all) => all,
  withSources = false,
) {
  const tx = withSources ? readArticles(db, 'highlights', 'subscriptions') : readArticles(db, 'highlights');
  const [rows, sources] = await Promise.all([
    tx.objectStore('highlights').index('by-time').getAll(),
    withSources ? tx.objectStore('subscriptions').getAll() : [],
  ]);
  const highlights = rows.reverse();
  const wanted = new Set<string>();
  for (const h of articlesFor(highlights)) wanted.add(h.document_id);
  const ids = [...wanted];
  const docs = new Map<string, Document>();
  for (let start = 0; start < ids.length; start += 256) {
    const page = ids.slice(start, start + 256);
    const articles = await Promise.all(page.map((id) => articleIn(tx, id)));
    articles.forEach((d, i) => {
      if (d) docs.set(page[i]!, d);
    });
  }
  return { highlights, docs, sources: new Map(sources.map((s) => [s.id, s.title])) };
}

export const allSubscriptions = (db: Db): Promise<Subscription[]> => db.getAll('subscriptions');

export async function searchLocal(
  db: Db, query: string, scope: SearchScope | undefined, current: () => boolean,
  articles: AsyncIterable<Document[]> = batches(db, 'documents', current),
): Promise<SearchHit[]> {
  const documents = scope === 'highlights' ? [] : articles;
  const highlights = scope === 'articles' ? [] : batches(db, 'highlights', current);
  const bodies = scope === 'highlights' ? undefined : (skip: Set<string>) => downloaded(db, skip, current);
  const hits = await scanLocal(documents, highlights, query, 40, bodies);
  if (!current()) return [];
  const ids = [...new Set(hits.flatMap((hit) => hit.type === 'highlight' ? [hit.highlight.document_id] : []))];
  const docs = ids.length ? await findDocuments(db, ids) : [];
  const titles = new Map(ids.map((id, i) => [id, docs[i]?.title ?? '']));
  return hits.map((hit) => hit.type === 'document' ? hit : { ...hit, document_title: titles.get(hit.highlight.document_id) ?? '' });
}

/** Keep each body and its title in one snapshot without copying an entire shelf of books. */
async function* downloaded(db: Db, skip: Set<string>, current: () => boolean) {
  if (!current()) return;
  for (const id of await db.getAllKeys('content')) {
    if (!current()) return;
    if (skip.has(id)) continue;
    const tx = db.transaction(['documents', 'content']);
    const document = await tx.objectStore('documents').get(id);
    if (!document) continue;
    const body = await tx.objectStore('content').get(id);
    if (!current()) return;
    if (body?.html) yield { document, html: body.html };
  }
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
