import type { SearchHit, SearchScope } from '../api/types.ts';
import { searchLocal } from '../replica/queries.ts';
import type { Replica } from '../replica/replica.ts';
import type { SearchRequest } from '../replica/search.worker.ts';

/** A new query or a server answer can stop the scan even in the middle of a large book. */
async function scan(request: SearchRequest, signal: AbortSignal): Promise<SearchHit[] | null> {
  const worker = new Worker(new URL('../replica/search.worker.ts', import.meta.url), { type: 'module' });
  let startup: ReturnType<typeof setTimeout> | undefined;
  try {
    return await new Promise<SearchHit[] | null>((resolve) => {
      // Before the first offline install, the script can hang on the same connection as the API.
      startup = setTimeout(() => resolve(null), 600);
      signal.addEventListener('abort', () => resolve([]), { once: true });
      worker.onmessage = (event: MessageEvent<SearchHit[] | null | 'ready'>) => {
        if (event.data === 'ready') {
          clearTimeout(startup);
          worker.postMessage(request);
        } else resolve(event.data);
      };
      worker.onerror = (event) => {
        event.preventDefault();
        resolve(null);
      };
    });
  } finally {
    clearTimeout(startup);
    worker.terminate();
  }
}

export async function searchOnDevice(r: Replica, query: string, scope: SearchScope | undefined, signal: AbortSignal): Promise<SearchHit[]> {
  const current = () => !signal.aborted && r.open;
  if (!current()) return [];
  // A browser can disallow workers or lack the script after a partial offline update.
  const result = await scan({ userId: r.userId, query, scope }, signal).catch(() => null);
  if (!current()) return [];
  return result ?? searchLocal(r.db, query, scope, current);
}
