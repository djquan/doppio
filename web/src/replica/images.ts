export const IMAGE_CACHE = 'doppio-images';

export function imageKey(url: string) {
  const { pathname, search } = new URL(url, 'http://any');
  return pathname + search;
}

/** Check one bookmarked scan page without listing the whole image cache. */
export async function hasCachedImage(url: string): Promise<boolean> {
  try {
    return !!(await globalThis.caches?.match(url, { cacheName: IMAGE_CACHE }));
  } catch {
    return false;
  }
}

/** Storage can be cleared independently of IndexedDB. Check the cache before promising media. */
export async function cachedImages(): Promise<Set<string>> {
  try {
    const cache = await globalThis.caches?.open(IMAGE_CACHE);
    if (cache) return new Set((await cache.keys()).map((request) => imageKey(request.url)));
  } catch {
    // Browsers can disable Cache Storage while leaving the local library available.
  }
  return new Set();
}

/** A failed image request can race a successful background download. Check the stored bytes first. */
export async function discardDamagedImage(path: string): Promise<boolean> {
  if (!path.startsWith('/api/v1/images/') || typeof createImageBitmap !== 'function') return false;
  try {
    if (!(await globalThis.caches?.has(IMAGE_CACHE))) return false;
    const cache = await caches.open(IMAGE_CACHE);
    const stored = await (await cache.match(path))?.blob();
    if (!stored) return false;
    try {
      const decoded = await createImageBitmap(stored);
      decoded.close();
      return false;
    } catch (error) {
      if (!(error instanceof DOMException && error.name === 'InvalidStateError')) return false;
    }
    const current = await (await cache.match(path))?.blob();
    if (!current || current.size !== stored.size) return false;
    const bytes = new Uint8Array(await stored.arrayBuffer());
    const latest = new Uint8Array(await current.arrayBuffer());
    if (!bytes.every((value, i) => value === latest[i])) return false;
    return await cache.delete(path);
  } catch {
    return false;
  }
}
