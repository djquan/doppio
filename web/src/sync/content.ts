import { settle, type Api } from '../api/client.ts';
import type { Document, DocumentPages, FilePage } from '../api/types.ts';
import { imagesInUse, type ContentRow } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';

export const DEFAULT_BUDGET = 200;
export const IMAGE_CACHE = 'doppio-images';
const RECENTLY_OPENED_MS = 24 * 3600 * 1000;

/** Documents worth keeping offline, best first: read later, then the inbox, then the newest unseen feed items. */
export function wantedOffline(docs: Document[]): Document[] {
  const readable = docs.filter((d) => d.content_state !== 'none');
  const newest = (a: Document, b: Document) => b.sort_at - a.sort_at;
  const of = (loc: Document['location']) => readable.filter((d) => d.location === loc).sort(newest);
  return [...of('later'), ...of('inbox'), ...of('feed').filter((d) => !d.seen)];
}

export interface Plan {
  fetch: string[];
  evict: string[];
}

/** Decide what to download and what to drop to stay within `budget` documents. */
export function planContent(input: {
  wanted: Document[];
  cached: ReadonlyMap<string, number>;
  protectedIds: ReadonlySet<string>;
  budget: number;
}): Plan {
  const keep = input.wanted.slice(0, input.budget);
  const keepIds = new Set(keep.map((d) => d.id));
  return {
    fetch: keep.filter((d) => input.cached.get(d.id) !== d.content_id).map((d) => d.id),
    evict: [...input.cached.keys()].filter((id) => !keepIds.has(id) && !input.protectedIds.has(id)),
  };
}

export function imagesIn(html: string): string[] {
  const out = new Set<string>();
  for (const m of html.matchAll(/<img\b[^>]*?\bsrc="([^"]+)"/gi)) {
    const src = m[1]!.replace(/&amp;/g, '&');
    if (src.startsWith('/api/v1/images/')) out.add(src);
  }
  return [...out];
}

/** What a sync has to know about a body on this device. */
type Stored = Pick<ContentRow, 'document_id' | 'content_id' | 'images' | 'opened_at'>;
const withoutBody = ({ document_id, content_id, images, opened_at }: ContentRow): Stored => ({ document_id, content_id, images, opened_at });

/** Takes one body into memory at a time, because together they can be a whole shelf of books. */
async function storedBodies(r: Replica): Promise<Map<string, Stored>> {
  const stored = new Map<string, Stored>();
  for (let at = await r.db.transaction('content').store.openCursor(); at; at = await at.continue()) {
    stored.set(at.key, withoutBody(at.value));
  }
  return stored;
}

/** A person can open or highlight a document while the downloads run. Check again in the transaction that evicts it. */
async function evict(r: Replica, candidates: string[]): Promise<string[]> {
  const tx = r.db.transaction(['content', 'outbox', 'highlights'], 'readwrite');
  const pending = new Set<string>();
  for (const { op } of await tx.objectStore('outbox').getAll()) {
    if (op.type === 'putHighlight') pending.add(op.body.document_id);
    else if (op.type === 'patchHighlight' || op.type === 'deleteHighlight') {
      const h = await tx.objectStore('highlights').get(op.id);
      if (h) pending.add(h.document_id);
    }
  }
  const content = tx.objectStore('content');
  const recent = Date.now() - RECENTLY_OPENED_MS;
  const evicted: string[] = [];
  for (const id of candidates) {
    if (pending.has(id)) continue;
    const body = await content.get(id);
    if (!body || body.opened_at > recent) continue;
    await content.delete(id);
    evicted.push(id);
  }
  await tx.done;
  return evicted;
}

export interface ImageDeps {
  fetchImage?: (url: string) => Promise<Response>;
  caches?: CacheStorage;
  /** Images Doppio said it cannot get. They are not asked for again until the app opens anew. */
  refused?: Set<string>;
}

export interface ContentDeps extends ImageDeps {
  budget: number;
  online?: () => boolean;
}

const imageKey = (url: string) => {
  const { pathname, search } = new URL(url, 'http://any');
  return pathname + search;
};

/**
 * Store the images that are missing on this device. The page does this and not the worker, which
 * does not see the first visit. Anything but an image or Doppio's own error ends the round, and
 * the next sync tries again.
 */
async function keepImages(r: Replica, urls: Iterable<string>, deps: ImageDeps): Promise<void> {
  const { fetchImage, refused = new Set() } = deps;
  const cache = await deps.caches?.open(IMAGE_CACHE);
  if (!cache || !fetchImage) return;
  const have = new Set((await cache.keys()).map((r) => imageKey(r.url)));
  const queue = [...new Set(urls)].filter((u) => !have.has(imageKey(u)) && !refused.has(u));
  const worker = async () => {
    for (let url = queue.shift(); url; url = queue.shift()) {
      try {
        const response = await fetchImage(url);
        const isImage = response.ok && response.headers.get('content-type')?.startsWith('image/');
        // Storing would wait for the rest of the image, and until then the person may sign out.
        if (isImage) await response.clone().arrayBuffer();
        if (!r.open) return;
        if (isImage) {
          await cache.put(url, response);
          continue;
        }
        const told = await settle(response.json().then((error: unknown) => ({ error, response })));
        if (!told.ok && (told.failure.code === 'not_found' || told.failure.code === 'upstream')) refused.add(url);
        else queue.length = 0;
      } catch {
        queue.length = 0;
      }
    }
  };
  await Promise.all([worker(), worker(), worker()]);
}

/** Drop stored images that no library in this browser shows any more, whoever it belongs to. */
export async function sweepImages(storage: CacheStorage | undefined): Promise<void> {
  if (!(await storage?.has(IMAGE_CACHE))) return;
  const used = new Set([...(await imagesInUse())].map(imageKey));
  const cache = await storage!.open(IMAGE_CACHE);
  for (const request of await cache.keys()) if (!used.has(imageKey(request.url))) await cache.delete(request);
}

/** Why there is no body: no answer from the server, or it has none. */
export type NoBody = 'offline' | 'missing';

/** `openedAt` says that the person is opening it now. */
async function store(r: Replica, api: Api, doc: Document, openedAt?: number): Promise<ContentRow | NoBody> {
  const { id } = doc;
  const res = await settle<{ document_id: string; content_id: number; html: string }>(
    api.GET('/api/v1/documents/{id}/content', { params: { path: { id } } }),
    { document_id: 'string', content_id: 'number', html: 'string' },
  );
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
  if (res.data.document_id !== id) return 'offline';
  // A sync, a deletion or a download of the PDF pages can finish while the body is on its way.
  const tx = r.db.transaction(['documents', 'content'], 'readwrite');
  const content = tx.objectStore('content');
  const [current, cached] = await Promise.all([tx.objectStore('documents').get(id), content.get(id)]);
  if (!current || (current.content_id !== doc.content_id && current.content_id !== res.data.content_id)) {
    await tx.done;
    return current && cached?.content_id === current.content_id ? cached : 'missing';
  }
  const row: ContentRow = {
    document_id: id,
    content_id: res.data.content_id,
    html: res.data.html,
    images: imagesIn(res.data.html),
    opened_at: Math.max(openedAt ?? 0, cached?.opened_at ?? 0),
    pages: cached?.content_id === res.data.content_id ? cached.pages : undefined,
  };
  await content.put(row);
  await tx.done;
  r.bus.emit(['content']);
  return row;
}

/** The body of a document, from the replica when it has it, otherwise from the server. */
export async function ensureContent(r: Replica, api: Api, doc: Document, deps: Pick<ContentDeps, 'fetchImage'> = {}): Promise<ContentRow | NoBody> {
  const now = Date.now();
  const tx = r.db.transaction('content', 'readwrite');
  const have = await tx.store.get(doc.id);
  if (have && have.content_id === doc.content_id) {
    const row = { ...have, opened_at: now };
    await tx.store.put(row);
    await tx.done;
    return row;
  }
  await tx.done;
  const got = await store(r, api, doc, now);
  if (typeof got === 'string') return have ?? got;
  void keepImages(r, got.images, { fetchImage: deps.fetchImage, caches: globalThis.caches });
  return got;
}

/** The pages of a PDF whose body is here, from the replica when it has them. */
export async function ensurePages(r: Replica, api: Api, body: ContentRow): Promise<FilePage[] | NoBody> {
  if (body.pages) return body.pages;
  const id = body.document_id;
  const res = await settle<DocumentPages>(api.GET('/api/v1/documents/{id}/pages', { params: { path: { id } } }), {
    document_id: 'string', content_id: 'number', pages: 'list',
  });
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
  if (res.data.document_id !== id) return 'offline';
  const { content_id, pages } = res.data;
  if (content_id !== body.content_id) return 'missing';
  const tx = r.db.transaction('content', 'readwrite');
  const now = await tx.store.get(id);
  if (now?.content_id === content_id) await tx.store.put({ ...now, pages });
  await tx.done;
  return pages;
}

/** Keep the offline set current: download what is missing and drop what no longer fits. */
export async function syncContent(r: Replica, api: Api, deps: ContentDeps): Promise<Plan> {
  const stored = await storedBodies(r);
  const wanted = wantedOffline(await r.db.getAll('documents'));
  const recent = Date.now() - RECENTLY_OPENED_MS;
  const plan = planContent({
    wanted,
    cached: new Map([...stored.values()].map((body) => [body.document_id, body.content_id])),
    protectedIds: new Set([...stored.values()].filter((body) => body.opened_at > recent).map((body) => body.document_id)),
    budget: deps.budget,
  });

  const fetchIds = new Set(plan.fetch);
  const queue = wanted.filter((doc) => fetchIds.has(doc.id));
  const worker = async () => {
    for (let doc = queue.shift(); doc; doc = queue.shift()) {
      if (deps.online && !deps.online()) return;
      const got = await store(r, api, doc);
      if (got === 'offline') return;
      if (got !== 'missing') stored.set(doc.id, withoutBody(got));
    }
  };
  await Promise.all([worker(), worker(), worker()]);

  if (plan.evict.length) plan.evict = await evict(r, plan.evict);
  if (plan.evict.length) {
    for (const id of plan.evict) stored.delete(id);
    r.bus.emit(['content']);
    await sweepImages(deps.caches);
  }
  if (!deps.online || deps.online()) await keepImages(r, [...stored.values()].flatMap((body) => body.images), deps);
  return plan;
}
