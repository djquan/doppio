export interface SharedPage {
  /** Empty when what was shared holds no web address. */
  url: string;
  title?: string;
}

/** The address in a piece of text, without the punctuation of the sentence around it. */
function addressIn(text: string | null): string | undefined {
  const url = text?.match(/https?:\/\/[^\s<>"]+/i)?.[0];
  if (!url) return;
  let extra = 0;
  for (const c of url) {
    if (c === ')') extra++;
    if (c === '(') extra--;
  }
  let end = url.length;
  while (end > 0) {
    const c = url[end - 1]!;
    if (c === ')' && extra > 0) extra--;
    else if (!/[.,;:!?'\]}\u2019\u201d]/.test(c)) break;
    end--;
  }
  return url.slice(0, end);
}

/** What the share target in the manifest was opened with. Android puts the address in `text`. */
export function sharedPage(search: string): SharedPage | null {
  const q = new URLSearchParams(search);
  const title = q.get('title');
  const text = q.get('text');
  const link = q.get('url');
  if (!title && !text && !link) return null;
  const inTitle = addressIn(title);
  const url = addressIn(link) ?? addressIn(text) ?? inTitle ?? '';
  return { url, title: title && !inTitle ? title.trim() : undefined };
}

/** Where public/share.js, which runs in the service worker, leaves files that were shared. */
const SHARED = 'doppio-shared';

function sharedCache(search: string): string | null {
  const id = new URLSearchParams(search).get('files');
  // A worker installed before shares got their own caches redirects to a bare ?files.
  if (id === null) return null;
  return id ? `${SHARED}-${id}` : SHARED;
}

/** The files that a share left here, or null if this was no share of files. None are left if it did not arrive. */
export async function sharedFiles(search: string): Promise<File[] | null> {
  const name = sharedCache(search);
  if (!name) return null;
  try {
    if (!(await caches.has(name))) return [];
    const cache = await caches.open(name);
    return await Promise.all(
      (await cache.keys()).map(async (key) => {
        const kept = (await cache.match(key))!;
        return new File([await kept.blob()], decodeURIComponent(kept.headers.get('x-name') ?? ''));
      }),
    );
  } catch {
    return [];
  }
}

export async function forgetSharedFiles(search: string): Promise<void> {
  const name = sharedCache(search);
  if (name) await globalThis.caches?.delete(name).catch(() => false);
}

/** Signing out also covers shares left behind by tabs that have since closed. */
export async function forgetAllSharedFiles(): Promise<void> {
  if (typeof caches === 'undefined') return;
  const names = await caches.keys().catch(() => []);
  const shares = names.filter((name) => name === SHARED || name.startsWith(`${SHARED}-`));
  await Promise.all(shares.map((name) => caches.delete(name).catch(() => false)));
}
