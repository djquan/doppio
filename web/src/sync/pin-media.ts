import type { Api } from '../api/client.ts';
import type { ContentInfo } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { ensurePages, keepImages, type ImageDeps } from './content.ts';

/** Page descriptions can be as large as the text. Only read them if the list of images is missing. */
async function pageImages(r: Replica, api: Api, info: ContentInfo): Promise<string[]> {
  if (info.page_images.length) return info.page_images;
  const body = await r.db.get('content', info.document_id);
  if (!body || body.content_id !== info.content_id) return [];
  const pages = await ensurePages(r, api, body);
  if (!Array.isArray(pages)) return [];
  const saved = await r.db.get('contentInfo', info.document_id);
  return saved?.content_id === info.content_id ? saved.page_images : [];
}

export async function keepPinnedMedia(
  r: Replica, api: Api, ids: string[], stored: ReadonlyMap<string, ContentInfo>, deps: ImageDeps,
) {
  const urls = new Set<string>();
  const pins = r.db.transaction('pins').store;
  const kinds = await Promise.all(ids.map((id) => pins.get(id)));
  let complete = true;
  for (const [i, id] of ids.entries()) {
    if (!r.open) return false;
    const info = stored.get(id);
    if (!info || !kinds[i]) continue;
    for (const url of info.images) urls.add(url);
    if (typeof kinds[i] === 'object') {
      const pages = await pageImages(r, api, info);
      if (!pages.length) complete = false;
      for (const url of pages) urls.add(url);
    }
  }
  if (!urls.size || !r.open) return complete;
  const refresh = () => r.bus.emit(['pins']);
  try {
    return await keepImages(r, urls, deps, refresh) && complete;
  } finally {
    if (r.open) refresh();
  }
}
