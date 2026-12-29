import { settle } from '../src/api/client.ts';
import type { Highlight, HighlightColor } from '../src/api/types.ts';
import { pageAddress } from '../src/lib/limits.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { pageKey } from '../src/lib/page-key.ts';
import { apiOf, connection, libraryOf, type Connection } from './connection.ts';
import type { Answer, Order, PageAnswers, PageHighlight, PageMessage, Refusal } from './messages.ts';
import { account, enqueue, forPage, type Target } from './outbox.ts';
import { problem, read, save, type Read } from './save.ts';

/**
 * The pages that the person let the highlighter into. Each address of each loaded page has an entry
 * of its own, so a highlight cannot reach the document of another tab, of the page that was in this
 * tab before, or of the address that this page had before. The entries go when the browser closes, and
 * not with their tab, because a page that closes still sends the note that was being typed.
 */
interface Entry {
  document: Target;
  /** Whose library that is, because the person may connect to another. */
  library: string;
  user: string | undefined;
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
  const address = pageAddress(url);
  if (!document && 'problem' in address) return;
  const entry: Entry = {
    document: document ?? { url, id: uuidv7(), at: Date.now() },
    library: libraryOf(to),
    user: await account(to),
  };
  await chrome.storage.session.set({ [nameOf(tabId, page, url)]: entry });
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
      const source = (await chrome.storage.session.get(name))[name] as Entry | undefined;
      if (!source || source.library !== library || (to.userId && source.user !== to.userId)) return NO_PAGE;
      if (typeof source.document === 'string') return source.document;
      const saved = await save(to, now, { loading: false, replace: false }, source.document);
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
  if (typeof known?.document !== 'string' || known.library !== libraryOf(to)) {
    await letIn(to, tabId, now, null);
    void saveFor(to, name, tabId, now);
  }
  if (await start(tabId, now)) await press();
}

async function pageOf(sender: chrome.runtime.Sender, address: string) {
  const to = await connection();
  if (!to) return { ok: false, why: 'not-connected', message: '' } satisfies Refusal;
  const tabId = sender.tab?.id;
  if (tabId === undefined || !sender.documentId) return NO_PAGE;
  const name = nameOf(tabId, sender.documentId, address);
  const entry = (await chrome.storage.session.get(name))[name] as Entry | undefined;
  if (!entry || entry.library !== libraryOf(to)) return NO_PAGE;
  const user = entry.user ?? await account(to);
  if (!user || (to.userId && to.userId !== user)) return NO_PAGE;
  const savePage = () => saveFor(to, name, tabId);
  return { to, user, tabId, page: sender.documentId, target: entry.document, savePage };
}

const INK = 'ink';
const lastInk = async () => ((await chrome.storage.local.get(INK))[INK] as HighlightColor | undefined) ?? 'yellow';
const rememberInk = (ink: HighlightColor) => chrome.storage.local.set({ [INK]: ink });

/** What the highlighter in a page asks for. */
export async function answer(message: PageMessage, sender: chrome.runtime.Sender): Promise<Answer<PageAnswers[PageMessage['kind']]>> {
  const found = await pageOf(sender, message.address);
  if ('ok' in found) return found;
  const { to, user, tabId, page, target, savePage } = found;
  if (message.kind === 'store') {
    const { edit } = message;
    if (edit.previousColor !== edit.color && !edit.remove) void rememberInk(edit.color).catch(() => {});
    return enqueue(to, user, { document: target, tabId, page, edit }, savePage);
  }
  const document = typeof target === 'string' ? target : await savePage();
  if (typeof document !== 'string') return document;
  const api = apiOf(to);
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
    case 'open': {
      const { id: openerTabId, index } = sender.tab!;
      await chrome.tabs.create({ url: `${to.server}/#/read/${document}?h=${message.id}`, index: index + 1, openerTabId: openerTabId! });
      return { ok: true };
    }
  }
}
