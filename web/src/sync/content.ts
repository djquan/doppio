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

/** Documents that must keep their body: a highlight is waiting to be sent, or the person just read them. */
async function protectedDocuments(r: Replica, stored: Iterable<Stored>): Promise<Set<string>> {
  const out = new Set<string>();
  for (const e of await r.db.getAll('outbox')) {
    const op = e.op;
    if (op.type === 'putHighlight') out.add(op.body.document_id);
    else if (op.type === 'patchHighlight' || op.type === 'deleteHighlight') {
      const h = await r.db.get('highlights', op.id);
      if (h) out.add(h.document_id);
    }
  }
  const recent = Date.now() - RECENTLY_OPENED_MS;
  for (const body of stored) if (body.opened_at > recent) out.add(body.document_id);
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
async function store(r: Replica, api: Api, id: string, openedAt?: number): Promise<ContentRow | NoBody> {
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
    opened_at: openedAt ?? (await r.db.get('content', id))?.opened_at ?? 0,
  };
  await r.db.put('content', row);
  r.bus.emit(['content']);
  return row;
}

/** The body of a document, from the replica when it has it, otherwise from the server. */
export async function ensureContent(r: Replica, api: Api, doc: Document, deps: Pick<ContentDeps, 'fetchImage'> = {}): Promise<ContentRow | NoBody> {
  const now = Date.now();
  const have = await r.db.get('content', doc.id);
  if (have && have.content_id === doc.content_id) {
    const row = { ...have, opened_at: now };
    await r.db.put('content', row);
    return row;
  }
  const got = await store(r, api, doc.id, now);
  if (typeof got === 'string') return have ?? got;
  void keepImages(r, got.images, { fetchImage: deps.fetchImage, caches: globalThis.caches });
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
  const stored = await storedBodies(r);
  const plan = planContent({
    wanted: wantedOffline(await r.db.getAll('documents')),
    cached: new Map([...stored.values()].map((body) => [body.document_id, body.content_id])),
    protectedIds: await protectedDocuments(r, stored.values()),
    budget: deps.budget,
  });

  const queue = [...plan.fetch];
  const worker = async () => {
    for (let id = queue.shift(); id; id = queue.shift()) {
      if (deps.online && !deps.online()) return;
      const got = await store(r, api, id);
      if (got === 'offline') return;
      if (got !== 'missing') stored.set(id, withoutBody(got));
    }
  };
  await Promise.all([worker(), worker(), worker()]);

  if (plan.evict.length) {
    const tx = r.db.transaction('content', 'readwrite');
    for (const id of plan.evict) {
      await tx.store.delete(id);
      stored.delete(id);
    }
    await tx.done;
    r.bus.emit(['content']);
    await sweepImages(deps.caches);
  }
  if (!deps.online || deps.online()) await keepImages(r, [...stored.values()].flatMap((body) => body.images), deps);
  return plan;
}
