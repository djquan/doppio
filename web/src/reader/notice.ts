import type { Document } from '../api/types.ts';

export interface Notice {
  text: string;
  hint?: string;
  /** The server tried and failed, so offer another try and the original page. */
  failed?: boolean;
}

/** How the download of a body went: still running, no answer from the server, or no body there. */
export type Download = 'loading' | 'offline' | 'missing';

const NOT_HERE: Notice = {
  text: 'This article is not saved on this device.',
  hint: 'It opens when Doppio can reach the server, and is kept for offline use after that.',
};
const LOADING: Notice = { text: 'Loading the article.' };

/** What to say above an article. `html` is the copy on this device, if there is one. */
export function noticeFor(doc: Pick<Document, 'content_state' | 'source'>, html: string | undefined, download: Download, offline: boolean): Notice | null {
  const fromFeed = doc.source === 'feed';
  const fromMail = doc.source === 'newsletter';
  const body = !!html?.trim();
  const unknown = html === undefined ? { loading: LOADING, offline: NOT_HERE, missing: null }[download] : null;

  switch (doc.content_state) {
    case 'none':
      return { text: fromMail ? 'Doppio no longer has the text of this mail, only your highlights.' : 'This is a book from Kindle. It has no text here, only your highlights.' };
    case 'pending':
      if (body) return { text: `Showing ${fromFeed ? 'what the feed sent' : 'the copy saved earlier'}. The full page is still being fetched.` };
      if (fromFeed && unknown) return unknown;
      if (offline || download === 'offline') return { text: 'This page has not been fetched yet. That happens when Doppio can reach the server.' };
      return { text: 'The page is still being fetched. It will appear here when it is ready.' };
    case 'failed':
      if (body && fromFeed) return { text: 'The page could not be fetched, so this is what the feed sent.', failed: true };
      if (body) return { text: 'The page could not be fetched again, so this is the copy saved earlier.', failed: true };
      return unknown ?? { text: 'The page could not be fetched.', failed: true };
    case 'ready':
      return body ? null : (unknown ?? { text: 'The server has no text for this article.', failed: !fromMail });
  }
}
