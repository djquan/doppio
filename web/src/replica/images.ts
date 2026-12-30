export const IMAGE_CACHE = 'doppio-images';

export function imageKey(url: string) {
  const { pathname, search } = new URL(url, 'http://any');
  return pathname + search;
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
