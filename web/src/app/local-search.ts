import type { SearchHit, SearchScope } from '../api/types.ts';
import { searchLocal } from '../replica/queries.ts';
import type { Replica } from '../replica/replica.ts';
import type { SearchRequest } from '../replica/search.worker.ts';

/** A new query or a server answer can stop a scan even in the middle of a large book. */
async function scan(worker: Worker, request: SearchRequest, signal: AbortSignal): Promise<SearchHit[] | null> {
  let startup: ReturnType<typeof setTimeout> | undefined;
  const listening = new AbortController();
  try {
    return await new Promise<SearchHit[] | null>((resolve) => {
      // Before the first offline install, the script can hang on the same connection as the API.
      startup = setTimeout(() => resolve(null), 600);
      signal.addEventListener('abort', () => resolve(null), { signal: listening.signal });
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
      worker.onmessageerror = () => resolve(null);
      worker.postMessage(null);
    });
  } finally {
    clearTimeout(startup);
    listening.abort();
    worker.onmessage = worker.onerror = worker.onmessageerror = null;
  }
}

/** Keep one worker between completed searches on this screen, never across sign-ins. */
export function localSearch(r: Replica) {
  let idle: Worker | undefined;
  let expiry: ReturnType<typeof setTimeout> | undefined;
  function close() {
    clearTimeout(expiry);
    idle?.terminate();
    idle = undefined;
  }
  async function find(query: string, scope: SearchScope | undefined, signal: AbortSignal): Promise<SearchHit[]> {
    const current = () => !signal.aborted && r.open;
    if (!current()) return [];
    let worker = idle;
    idle = undefined;
    clearTimeout(expiry);
    try {
      worker ??= new Worker(new URL('../replica/search.worker.ts', import.meta.url), { type: 'module' });
      const hits = await scan(worker, { userId: r.userId, query, scope }, signal);
      if (!current()) return [];
      if (hits) {
        idle = worker;
        expiry = setTimeout(close, 60_000);
        return hits;
      }
    } catch {
      // Browsers can disallow workers or lack the script after a partial offline update.
    } finally {
      if (worker !== idle) worker?.terminate();
    }
    return current() ? searchLocal(r.db, query, scope, current) : [];
  }
  return { find, close };
}
