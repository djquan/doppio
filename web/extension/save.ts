import { settle, type ApiFailure } from '../src/api/client.ts';
import type { Document } from '../src/api/types.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { capture, type Captured } from './capture.ts';
import { apiOf, connection } from './connection.ts';

/** What the popup asks for: save what is in this tab. */
export interface SaveRequest {
  tabId: number;
  /** What Chrome knew of the tab, for a page that cannot be read. Empty while a page is starting. */
  url: string;
  title: string;
  loading: boolean;
  /** Put this page in the place of the copy that is saved. */
  replace: boolean;
}

export type Saved =
  /** `isNew` is false when it was in the library already. `whole` is false when only the link went. */
  | { ok: true; document: Document; isNew: boolean; whole: boolean }
  | { ok: false; why: 'not-connected' | 'not-a-page' | 'too-early' | 'signed-out' | 'unreachable' | 'refused'; message: string };

const TITLE_MAX = 500;
/** Sending a long page over a slow line takes a while. Chrome ends a worker that waits 30 s. */
const LONG = { quiet: 28_000, visiting: 28_000 };

function problem(failure: ApiFailure): Saved {
  const why = failure.status === 'network' ? 'unreachable' : failure.status === 401 ? 'signed-out' : 'refused';
  return { ok: false, why, message: failure.message };
}

/** Some pages do not let an extension in, such as the browser's own PDF viewer. */
async function read({ tabId, url, title }: SaveRequest): Promise<Captured> {
  try {
    // At once, because a page can go on loading forever.
    const [frame] = await chrome.scripting.executeScript({ target: { tabId }, func: capture, injectImmediately: true });
    if (frame?.result) return frame.result;
  } catch {}
  return { url, title, html: null };
}

export async function save(request: SaveRequest): Promise<Saved> {
  const to = await connection();
  if (!to) return { ok: false, why: 'not-connected', message: '' };
  const { url, title, html } = await read(request);
  // Chrome takes back its permission to read the page if that was given just as the page came in.
  if (!url && request.loading) return { ok: false, why: 'too-early', message: '' };
  if (!/^https?:/.test(url)) return { ok: false, why: 'not-a-page', message: '' };
  const id = uuidv7();
  const params = { path: { id } };
  const body = { url, at: Date.now() };
  // The document has our id only if this made it, also when an answer was lost on the way.
  const saved = (document: Document, whole: boolean): Saved => ({ ok: true, document, isNew: document.id === id, whole });

  if (html !== null) {
    const page = await settle<Document>(apiOf(to, LONG).PUT('/api/v1/documents/{id}', { params, body: { ...body, html, replace: request.replace } }));
    if (page.ok) return saved(page.data, true);
    // Nothing to read in it, too much of it, or too slow a line. The link is still worth keeping.
    if (request.replace || ![400, 413, 'network'].includes(page.failure.status)) return problem(page.failure);
  }
  if (request.replace) return { ok: false, why: 'refused', message: 'This page cannot be read.' };
  const link = await settle<Document>(apiOf(to).PUT('/api/v1/documents/{id}', { params, body: { ...body, title: title.slice(0, TITLE_MAX) } }));
  return link.ok ? saved(link.data, false) : problem(link.failure);
}
