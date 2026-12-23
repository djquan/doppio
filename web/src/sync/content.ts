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

/** Documents that must keep their body: a highlight is waiting to be sent, or the person just read them. */
export async function protectedDocuments(r: Replica, now: number): Promise<Set<string>> {
  const out = new Set<string>();
  for (const e of await r.db.getAll('outbox')) {
    const op = e.op;
    if (op.type === 'putHighlight') out.add(op.body.document_id);
    else if (op.type === 'patchHighlight' || op.type === 'deleteHighlight') {
      const h = await r.db.get('highlights', op.id);
      if (h) out.add(h.document_id);
    }
  }
  for (const row of await r.db.getAll('content')) if (now - row.opened_at < RECENTLY_OPENED_MS) out.add(row.document_id);
  return out;
}

export interface ImageDeps {
  fetchImage?: (url: string) => Promise<Response>;
  caches?: CacheStorage;
  /** Images Doppio said it cannot get. They are not asked for again until the app opens anew. */
  refused?: Set<string>;
}

export interface ContentDeps extends ImageDeps {
  budget: number;
  now?: () => number;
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
export async function keepImages(urls: Iterable<string>, deps: ImageDeps): Promise<void> {
  const { fetchImage, refused = new Set() } = deps;
  const cache = await deps.caches?.open(IMAGE_CACHE);
  if (!cache || !fetchImage) return;
  const have = new Set((await cache.keys()).map((r) => imageKey(r.url)));
  const queue = [...new Set(urls)].filter((u) => !have.has(imageKey(u)) && !refused.has(u));
  const worker = async () => {
    for (let url = queue.shift(); url; url = queue.shift()) {
      try {
        const response = await fetchImage(url);
        if (response.ok && response.headers.get('content-type')?.startsWith('image/')) {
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

async function store(r: Replica, api: Api, id: string, now: number): Promise<ContentRow | NoBody> {
  const res = await settle<{ document_id: string; content_id: number; html: string }>(
    api.GET('/api/v1/documents/{id}/content', { params: { path: { id } } }),
    { content_id: 'number', html: 'string' },
  );
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
  const row: ContentRow = {
    document_id: id,
    content_id: res.data.content_id,
    html: res.data.html,
    images: imagesIn(res.data.html),
    fetched_at: now,
    opened_at: 0,
  };
  const old = await r.db.get('content', id);
  if (old) row.opened_at = old.opened_at;
  await r.db.put('content', row);
  r.bus.emit(['content']);
  return row;
}

/** The body of a document, from the replica when it has it, otherwise from the server. */
export async function ensureContent(r: Replica, api: Api, doc: Document, deps: Pick<ContentDeps, 'now' | 'fetchImage'> = {}): Promise<ContentRow | NoBody> {
  const now = (deps.now ?? Date.now)();
  const have = await r.db.get('content', doc.id);
  if (have && have.content_id === doc.content_id) {
    await r.db.put('content', { ...have, opened_at: now });
    return { ...have, opened_at: now };
  }
  const got = await store(r, api, doc.id, now);
  if (typeof got === 'string') return have ?? got;
  got.opened_at = now;
  void keepImages(got.images, { fetchImage: deps.fetchImage, caches: globalThis.caches });
  await r.db.put('content', got);
  return got;
}

/** The pages of a PDF whose body is here, from the replica when it has them. */
export async function ensurePages(r: Replica, api: Api, body: ContentRow): Promise<FilePage[] | NoBody> {
  if (body.pages) return body.pages;
  const id = body.document_id;
  const res = await settle<DocumentPages>(api.GET('/api/v1/documents/{id}/pages', { params: { path: { id } } }), { content_id: 'number', pages: 'list' });
  if (!res.ok) return res.failure.status === 'network' ? 'offline' : 'missing';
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
  const now = (deps.now ?? Date.now)();
  const wanted = wantedOffline(await r.db.getAll('documents'));
  const cachedRows = await r.db.getAll('content');
  const plan = planContent({
    wanted,
    cached: new Map(cachedRows.map((c) => [c.document_id, c.content_id])),
    protectedIds: await protectedDocuments(r, now),
    budget: deps.budget,
  });

  const queue = [...plan.fetch];
  const worker = async () => {
    for (let id = queue.shift(); id; id = queue.shift()) {
      if (deps.online && !deps.online()) return;
      if ((await store(r, api, id, now)) === 'offline') return;
    }
  };
  await Promise.all([worker(), worker(), worker()]);

  if (plan.evict.length) {
    const tx = r.db.transaction('content', 'readwrite');
    for (const id of plan.evict) await tx.store.delete(id);
    await tx.done;
    r.bus.emit(['content']);
    await sweepImages(deps.caches);
  }
  if (!deps.online || deps.online()) await keepImages((await r.db.getAll('content')).flatMap((c) => c.images), deps);
  return plan;
}
