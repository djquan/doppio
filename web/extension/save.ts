import { isNotFound, settle, type ApiFailure } from '../src/api/client.ts';
import type { Document } from '../src/api/types.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { capture, type Captured } from './capture.ts';
import { apiOf, type Connection } from './connection.ts';
import type { Refusal, Saved, SaveRequest } from './messages.ts';

const TITLE_MAX = 500;
/** Sending a long page over a slow line takes a while. Chrome ends a worker that waits 30 s. */
const LONG = { quiet: 28_000, visiting: 28_000, sending: 28_000 };

const WHY: Partial<Record<ApiFailure['status'], Refusal['why']>> = { network: 'unreachable', 401: 'signed-out', 403: 'read-only' };

export function problem(failure: ApiFailure): Refusal {
  return { ok: false, why: isNotFound(failure) ? 'gone' : WHY[failure.status] ?? 'refused', message: failure.message };
}

/** What a tab shows, and Chrome's name for that page if the extension was let in. */
export type Read = Captured & { page?: string };

/** Some pages do not let an extension in, such as the browser's own PDF viewer. */
export async function read({ tabId, url, title }: Pick<SaveRequest, 'tabId' | 'url' | 'title'>): Promise<Read> {
  try {
    // At once, because a page can go on loading forever.
    const [frame] = await chrome.scripting.executeScript({ target: { tabId }, func: capture, injectImmediately: true });
    if (frame?.result) return { ...frame.result, page: frame.documentId };
  } catch {}
  return { url, title, html: null };
}

export async function save(to: Connection, { url, title, html }: Read, { loading, replace }: Pick<SaveRequest, 'loading' | 'replace'>, initial?: { id: string; at: number }): Promise<Saved> {
  // Chrome takes back its permission to read the page if that was given just as the page came in.
  if (!url && loading) return { ok: false, why: 'too-early', message: '' };
  if (!/^https?:/.test(url)) return { ok: false, why: 'not-a-page', message: '' };
  const { id, at } = initial ?? { id: uuidv7(), at: Date.now() };
  const params = { path: { id } };
  const body = { url, at };
  // The document has our id only if this made it, also when an answer was lost on the way.
  const saved = (document: Document, whole: boolean): Saved => ({ ok: true, document, isNew: document.id === id, whole, highlighting: false });

  if (html !== null) {
    const page = await settle<Document>(apiOf(to, { patience: LONG }).PUT('/api/v1/documents/{id}', { params, body: { ...body, html, replace } }));
    if (page.ok) return saved(page.data, true);
    // Nothing to read in it, too much of it, or too slow a line. The link is still worth keeping.
    if (replace || ![400, 413, 'network'].includes(page.failure.status)) return problem(page.failure);
  }
  if (replace) return { ok: false, why: 'refused', message: 'This page cannot be read.' };
  const link = await settle<Document>(apiOf(to).PUT('/api/v1/documents/{id}', { params, body: { ...body, title: title.slice(0, TITLE_MAX) } }));
  return link.ok ? saved(link.data, false) : problem(link.failure);
}
