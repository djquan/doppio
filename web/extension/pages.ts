import { isNotFound, settle } from '../src/api/client.ts';
import type { Document, Highlight, HighlightColor } from '../src/api/types.ts';
import { pageKey } from '../src/lib/page-key.ts';
import { apiOf, connection, libraryOf, type Connection } from './connection.ts';
import type { Answer, Order, PageAnswers, PageHighlight, PageMessage, Refusal } from './messages.ts';
import { problem, read, save, type Read } from './save.ts';

/**
 * The pages that the person let the highlighter into. Each address of each loaded page has an entry
 * of its own, so a highlight cannot reach the document of another tab, of the page that was in this
 * tab before, or of the address that this page had before. The entries go when the browser closes, and
 * not with their tab, because a page that closes still sends the note that was being typed.
 */
interface Entry {
  /** Null while the page is not saved, which the first request then does. */
  document: string | null;
  /** Whose library that is, because the person may connect to another. */
  library: string;
}
const PREFIX = 'page ';
const nameOf = (tabId: number, page: string, address: string) => `${PREFIX}${tabId} ${page} ${pageKey(address)}`;
const entries = async () => Object.entries(await chrome.storage.session.get(null)).filter(([name]) => name.startsWith(PREFIX)) as [string, Entry][];

const NO_PAGE: Refusal = { ok: false, why: 'no-page', message: '' };

/** A page that was read, and that a script can run in. */
export type Open = Read & { page: string };
export const isOpen = (read: Read): read is Open => read.page !== undefined && read.html !== null;

/** Let the highlighter into a page. Without a document, the first request from there saves the page. */
export async function letIn(to: Connection, tabId: number, { page, url }: Open, document: string | null): Promise<void> {
  await chrome.storage.session.set({ [nameOf(tabId, page, url)]: { document, library: libraryOf(to) } satisfies Entry });
}

/** False when the tab shows another page by now. */
export async function start(tabId: number, { page }: Open): Promise<boolean> {
  const target = { tabId, documentIds: [page] };
  try {
    await chrome.scripting.insertCSS({ target, files: ['painted.css'] });
    await chrome.scripting.executeScript({ target, files: ['highlighter.js'], injectImmediately: true });
    return true;
  } catch {
    return false;
  }
}

/** Stop highlighting in the pages of this document, or in all. */
export async function stop(document?: string): Promise<void> {
  const gone = (await entries()).filter(([, entry]) => !document || entry.document === document);
  await chrome.storage.session.remove(gone.map(([name]) => name));
  for (const [name] of gone) {
    const [, tabId, documentId] = name.split(' ') as [string, string, string];
    void chrome.tabs.sendMessage(Number(tabId), 'stop' satisfies Order, { documentId }).catch(() => {});
  }
}

/** Saves on their way, so that all requests of one page wait for the same one. */
const saving = new Map<string, Promise<string | Refusal>>();

function saveFor(to: Connection, name: string, tabId: number, captured?: Open): Promise<string | Refusal> {
  const library = libraryOf(to);
  const key = `${library} ${name}`;
  const existing = saving.get(key);
  if (existing) return existing;
  const reading = captured ? Promise.resolve(captured) : read({ tabId, url: '', title: '' });
  const work = reading
    .then(async (now) => {
      if (!isOpen(now) || nameOf(tabId, now.page, now.url) !== name) return NO_PAGE;
      const saved = await save(to, now, { loading: false, replace: false });
      if (!saved.ok) return saved;
      const entry = (await chrome.storage.session.get(name))[name] as Entry | undefined;
      if (entry?.library === library) await chrome.storage.session.set({ [name]: { ...entry, document: saved.document.id } satisfies Entry });
      return saved.document.id;
    })
    .finally(() => saving.delete(key));
  saving.set(key, work);
  return work;
}

/** Highlight what is selected in this tab, and save the page if that was not done. */
export async function shortcut({ id: tabId, url = '', title = '' }: chrome.tabs.Tab): Promise<void> {
  if (tabId === undefined) return;
  const press = () => chrome.tabs.sendMessage<boolean>(tabId, 'shortcut' satisfies Order, { frameId: 0 }).catch(() => false);
  if (await press()) return;
  const to = await connection();
  const now = await read({ tabId, url, title });
  // The popup says why this is not possible, and what to do.
  if (!to || !isOpen(now)) return chrome.action.openPopup().catch(() => chrome.action.setBadgeText({ tabId, text: '!' }));
  const name = nameOf(tabId, now.page, now.url);
  const known = (await chrome.storage.session.get(name))[name] as Entry | undefined;
  if (!known?.document || known.library !== libraryOf(to)) {
    await letIn(to, tabId, now, null);
    void saveFor(to, name, tabId, now);
  }
  if (await start(tabId, now)) await press();
}

async function documentOf(sender: chrome.runtime.Sender, address: string): Promise<{ to: Connection; document: string } | Refusal> {
  const to = await connection();
  if (!to) return { ok: false, why: 'not-connected', message: '' };
  const tabId = sender.tab?.id;
  if (tabId === undefined || !sender.documentId) return NO_PAGE;
  const name = nameOf(tabId, sender.documentId, address);
  const entry = (await chrome.storage.session.get(name))[name] as Entry | undefined;
  if (!entry || entry.library !== libraryOf(to)) return NO_PAGE;
  const document = entry.document ?? (await saveFor(to, name, tabId));
  return typeof document === 'string' ? { to, document } : document;
}

const INK = 'ink';
const lastInk = async () => ((await chrome.storage.local.get(INK))[INK] as HighlightColor | undefined) ?? 'yellow';
const rememberInk = (ink: HighlightColor) => chrome.storage.local.set({ [INK]: ink });

const forPage = ({ id, quote, note, color, anchor }: Highlight): PageHighlight => ({
  id,
  quote,
  note,
  color,
  around: anchor ? { start: anchor.start, prefix: anchor.prefix, suffix: anchor.suffix } : null,
});

/** What the highlighter in a page asks for. */
export async function answer(message: PageMessage, sender: chrome.runtime.Sender): Promise<Answer<PageAnswers[PageMessage['kind']]>> {
  const found = await documentOf(sender, message.address);
  if ('ok' in found) return found;
  const { to, document } = found;
  const api = apiOf(to);
  const one = async (call: Parameters<typeof settle>[0]): Promise<Answer<{ highlight: PageHighlight }>> => {
    const res = await settle<Highlight>(call, { id: 'string', quote: 'string' });
    return res.ok ? { ok: true, highlight: forPage(res.data) } : problem(res.failure);
  };
  switch (message.kind) {
    case 'list': {
      const highlights: PageHighlight[] = [];
      let before: string | undefined;
      do {
        const res = await settle<{ highlights: Highlight[]; next?: string | null }>(
          api.GET('/api/v1/highlights', { params: { query: { document_id: document, limit: 200, before } } }),
          { highlights: 'list' },
        );
        if (!res.ok) return problem(res.failure);
        highlights.push(...res.data.highlights.map(forPage));
        before = res.data.next ?? undefined;
      } while (before);
      return { ok: true, highlights, ink: await lastInk() };
    }
    case 'highlight': {
      const { id, quote, prefix, suffix, color, at } = message;
      await rememberInk(color);
      // Where it is on the page says nothing about Doppio's copy. An empty span makes the server look for the words.
      const anchor = { content_id: 0, start: 0, end: 0, prefix, suffix };
      const made = await one(api.PUT('/api/v1/highlights/{id}', { params: { path: { id } }, body: { document_id: document, quote, anchor, color, at } }));
      if (made.ok || made.why !== 'gone') return made;
      // Either a highlight with this id was deleted, or Doppio does not know the document.
      const there = await settle<Document>(api.GET('/api/v1/documents/{id}', { params: { path: { id: document } } }));
      if (there.ok) return made;
      return isNotFound(there.failure) ? NO_PAGE : problem(there.failure);
    }
    case 'color': {
      const { id, color, at } = message;
      await rememberInk(color);
      return one(api.PATCH('/api/v1/highlights/{id}', { params: { path: { id } }, body: { color, at } }));
    }
    case 'note': {
      const { id, note, was, at } = message;
      return one(api.PATCH('/api/v1/highlights/{id}', { params: { path: { id } }, body: { note, note_was: was, at } }));
    }
    case 'delete': {
      const res = await settle<undefined>(api.DELETE('/api/v1/highlights/{id}', { params: { path: { id: message.id } } }), 'nothing');
      return res.ok || isNotFound(res.failure) ? { ok: true } : problem(res.failure);
    }
    case 'open': {
      const { id: openerTabId, index } = sender.tab!;
      await chrome.tabs.create({ url: `${to.server}/#/read/${document}?h=${message.id}`, index: index + 1, openerTabId: openerTabId! });
      return { ok: true };
    }
  }
}
