export interface SharedPage {
  /** Empty when what was shared holds no web address. */
  url: string;
  title?: string;
}

/** The address in a piece of text, without the punctuation of the sentence around it. */
function addressIn(text: string | null): string | undefined {
  let url = text?.match(/https?:\/\/[^\s<>"]+/i)?.[0];
  while (url) {
    const unopened = url.endsWith(')') && url.split(')').length > url.split('(').length;
    if (!unopened && !/[.,;:!?'\]}\u2019\u201d]$/.test(url)) return url;
    url = url.slice(0, -1);
  }
}

/** What the share target in the manifest was opened with. Android puts the address in `text`. */
export function sharedPage(search: string): SharedPage | null {
  const q = new URLSearchParams(search);
  const [title, text, link] = ['title', 'text', 'url'].map((k) => q.get(k)) as (string | null)[];
  if (!title && !text && !link) return null;
  const url = addressIn(link!) ?? addressIn(text!) ?? addressIn(title!) ?? '';
  return { url, title: title && !addressIn(title) ? title.trim() : undefined };
}

/** Where public/share.js, which runs in the service worker, leaves files that were shared. */
const SHARED = 'doppio-shared';

/** The files that a share left here, or null if this was no share of files. None are left if it did not arrive. */
export async function sharedFiles(search: string): Promise<File[] | null> {
  if (!new URLSearchParams(search).has('files')) return null;
  try {
    const cache = await caches.open(SHARED);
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

export async function forgetSharedFiles(): Promise<void> {
  await globalThis.caches?.delete(SHARED).catch(() => false);
}
