import { settle, type Api } from '../api/client.ts';
import type { Document, DocumentPages, FilePage } from '../api/types.ts';
import { imagesInUse, type ContentInfo, type ContentRow } from '../replica/db.ts';
import { IMAGE_CACHE, imageKey } from '../replica/images.ts';
import { wantedOffline } from '../replica/queries.ts';
import type { Replica } from '../replica/replica.ts';

export const DEFAULT_BUDGET = 200;
const RECENTLY_OPENED_MS = 24 * 3600 * 1000;

export interface Plan {
  fetch: string[];
  evict: string[];
}

/** The wanted list already fits the offline budget. */
export function planContent(input: {
  wanted: Document[];
  cached: ReadonlyMap<string, number>;
  protectedIds: ReadonlySet<string>;
}): Plan {
  const keep = input.wanted;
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

/** A person can open or highlight a document while the downloads run. Check again in the transaction that evicts it. */
async function evict(r: Replica, candidates: string[]): Promise<string[]> {
  const tx = r.db.transaction(['content', 'contentInfo', 'outbox', 'highlights', 'pins'], 'readwrite');
  const pending = new Set(await tx.objectStore('pins').getAllKeys());
  for (const { op } of await tx.objectStore('outbox').getAll()) {
    if (op.type === 'putHighlight') pending.add(op.body.document_id);
    else if (op.type === 'patchHighlight' || op.type === 'deleteHighlight') {
      const h = await tx.objectStore('highlights').get(op.id);
      if (h) pending.add(h.document_id);
    }
  }
  const info = tx.objectStore('contentInfo');
  const recent = Date.now() - RECENTLY_OPENED_MS;
  const evicted: string[] = [];
  for (const id of candidates) {
    if (pending.has(id)) continue;
    const body = await info.get(id);
    if (!body || body.opened_at > recent) continue;
    await Promise.all([tx.objectStore('content').delete(id), info.delete(id)]);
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

/**
 * Store the images that are missing on this device. The page does this and not the worker, which
 * does not see the first visit. Anything but an image or Doppio's own error ends the round, and
 * the next sync tries again.
 */
export async function keepImages(r: Replica, urls: Iterable<string>, deps: ImageDeps, progress?: () => void): Promise<boolean> {
  const { fetchImage, refused = new Set() } = deps;
  const cache = await deps.caches?.open(IMAGE_CACHE);
  if (!cache || !fetchImage) return false;
  const have = new Set((await cache.keys()).map((r) => imageKey(r.url)));
  const missing = [...new Set(urls)].filter((u) => !have.has(imageKey(u)));
  const queue = missing.filter((u) => !refused.has(u) && u.startsWith('/api/v1/images/'));
  let saved = 0;
  let next = Date.now() + 500;
  const worker = async () => {
    for (let url = queue.shift(); url; url = queue.shift()) {
      if (!r.open) return;
      try {
        const response = await fetchImage(url);
        const isImage = response.ok && response.headers.get('content-type')?.startsWith('image/');
        // Storing would wait for the rest of the image, and until then the person may sign out.
        if (isImage && !(await response.clone().arrayBuffer()).byteLength) {
          queue.length = 0;
          return;
        }
        if (!r.open) return;
        if (isImage) {
          await cache.put(url, response);
          saved++;
          if (progress && r.open && Date.now() >= next) {
            progress();
            next = Date.now() + 500;
          }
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
  return saved === missing.length;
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

interface Temporary<T> {
  temporary: T;
}

/** The browser may reject a request or the commit itself when the disk is full. */
async function cacheIfRoom(...operations: Promise<unknown>[]): Promise<boolean> {
  try {
    await Promise.all(operations);
    return true;
  } catch (error) {
    if (error instanceof DOMException && error.name === 'QuotaExceededError') return false;
    throw error;
  }
}

/** `openedAt` says that the person is opening it now. */
async function store(r: Replica, api: Api, doc: Document, openedAt?: number): Promise<ContentInfo | Temporary<ContentRow> | NoBody> {
  const { id } = doc;
  const res = await settle<{ document_id: string; content_id: number; html: string }>(
    api.GET('/api/v1/documents/{id}/content', { params: { path: { id } } }),
    { document_id: 'string', content_id: 'number', html: 'string' },
  );
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
  if (res.data.document_id !== id) return 'offline';
  // A sync, a deletion or a download of the PDF pages can finish while the body is on its way.
  const tx = r.db.transaction(['documents', 'content', 'contentInfo'], 'readwrite');
  const content = tx.objectStore('content');
  const info = tx.objectStore('contentInfo');
  const [current, cached] = await Promise.all([tx.objectStore('documents').get(id), info.get(id)]);
  if (!current || (current.content_id !== doc.content_id && current.content_id !== res.data.content_id)) {
    await tx.done;
    return current && cached?.content_id === current.content_id ? cached : 'missing';
  }
  const { content_id, html } = res.data;
  const same = cached?.content_id === content_id;
  const pages = same ? (await content.get(id))?.pages : undefined;
  const row: ContentInfo = {
    document_id: id,
    content_id,
    images: imagesIn(html),
    page_images: same ? cached.page_images : [],
    opened_at: Math.max(openedAt ?? 0, cached?.opened_at ?? 0),
  };
  const body = { document_id: id, content_id, html, pages };
  if (!(await cacheIfRoom(content.put(body), info.put(row), tx.done))) return { temporary: body };
  r.bus.emit(['content']);
  return row;
}

/** Keep the copy on screen safe from eviction, even while fetching a newer one. */
export async function ensureContent(r: Replica, api: Api, doc: Document, deps: Pick<ContentDeps, 'fetchImage'> = {}): Promise<ContentInfo | Temporary<ContentRow> | NoBody> {
  const now = Date.now();
  const tx = r.db.transaction('contentInfo', 'readwrite');
  const have = await tx.store.get(doc.id);
  if (have) {
    have.opened_at = now;
    await cacheIfRoom(tx.store.put(have), tx.done);
  } else await tx.done;
  if (have?.content_id === doc.content_id) return have;
  const got = await store(r, api, doc, now);
  // The reader still shows the stored copy. It needs the failure to retry after reconnection.
  if (typeof got === 'string' || 'temporary' in got) return got;
  if (got.images.length) void keepImages(r, got.images, { fetchImage: deps.fetchImage, caches: globalThis.caches }).catch(() => false);
  return got;
}

/** The pages of a PDF whose body is here, from the replica when it has them. */
export async function ensurePages(r: Replica, api: Api, body: ContentRow): Promise<FilePage[] | Temporary<FilePage[]> | NoBody> {
  if (body.pages) return body.pages;
  const id = body.document_id;
  const res = await settle<DocumentPages>(api.GET('/api/v1/documents/{id}/pages', { params: { path: { id } } }), {
    document_id: 'string', content_id: 'number', pages: 'list',
  });
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
  if (res.data.document_id !== id) return 'offline';
  const { content_id, pages } = res.data;
  if (content_id !== body.content_id) return 'missing';
  const tx = r.db.transaction(['content', 'contentInfo'], 'readwrite');
  const content = tx.objectStore('content');
  const info = tx.objectStore('contentInfo');
  const [now, cached] = await Promise.all([content.get(id), info.get(id)]);
  if (now?.content_id === content_id && cached?.content_id === content_id) {
    const saved = await cacheIfRoom(
      content.put({ ...now, pages }),
      info.put({ ...cached, page_images: pages.map((p) => p.image_url) }),
      tx.done,
    );
    if (!saved) return { temporary: pages };
  } else await tx.done;
  return pages;
}

/** Keep the offline set current: download what is missing and drop what no longer fits. */
export async function syncContent(r: Replica, api: Api, deps: ContentDeps): Promise<Plan> {
  const stored = new Map((await r.db.getAll('contentInfo')).map((row) => [row.document_id, row]));
  const { documents: wanted, scans } = await wantedOffline(r.db, deps.budget);
  const recent = Date.now() - RECENTLY_OPENED_MS;
  const plan = planContent({
    wanted,
    cached: new Map([...stored.values()].map((body) => [body.document_id, body.content_id])),
    protectedIds: new Set([...stored.values()].filter((body) => body.opened_at > recent).map((body) => body.document_id)),
  });

  const fetchIds = new Set(plan.fetch);
  const queue = wanted.filter((doc) => fetchIds.has(doc.id));
  const worker = async () => {
    for (let doc = queue.shift(); doc; doc = queue.shift()) {
      if (deps.online && !deps.online()) return;
      const got = await store(r, api, doc);
      if (got === 'offline') return;
      if (got === 'missing') continue;
      if ('temporary' in got) {
        queue.length = 0;
        return;
      }
      stored.set(doc.id, got);
    }
  };
  await Promise.all([worker(), worker(), worker()]);

  // Keep a readable fallback for each empty slot until its replacement reaches disk.
  const missing = plan.fetch.filter((id) => !stored.has(id)).length;
  if (missing) {
    plan.evict.sort((a, b) => stored.get(b)!.opened_at - stored.get(a)!.opened_at);
    plan.evict = plan.evict.slice(missing);
  }
  if (plan.evict.length) plan.evict = await evict(r, plan.evict);
  if (plan.evict.length) {
    for (const id of plan.evict) stored.delete(id);
    r.bus.emit(['content']);
    await sweepImages(deps.caches);
  }
  if (r.open && (!deps.online || deps.online())) {
    const ids = await r.db.getAllKeys('pins');
    const pins = new Set(ids);
    if ((ids.length || scans.length) && deps.caches && deps.fetchImage) {
      const { keepOfflineMedia } = await import('./pin-media.ts');
      await keepOfflineMedia(r, api, ids, stored, deps, scans);
    }
    const rest = [...stored.values()].flatMap((body) => pins.has(body.document_id) ? [] : body.images);
    if (rest.length && r.open) await keepImages(r, rest, deps);
  }
  return plan;
}
