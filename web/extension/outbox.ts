import { isNotFound, settle, USER } from '../src/api/client.ts';
import type { Document, Highlight, User } from '../src/api/types.ts';
import { apiOf, connection, type Connection } from './connection.ts';
import type { Answer, Edit, Order, PageAnswers, PageHighlight, Refusal } from './messages.ts';
import { problem } from './save.ts';

const ALARM = 'send-highlights';
const PREFIX = 'highlight ';
// A first highlight made by shortcut can precede the page save. Retain the link, never the page HTML.
export type Target = string | { url: string; id: string; at: number };
type SavePage = () => Promise<string | Refusal>;

interface Pending {
  document: Target;
  tabId: number;
  page: string;
  edit: Edit;
}
type Result = Answer<PageAnswers['store']>;
const changed: Refusal = { ok: false, why: 'no-page', message: '' };
const prefixFor = (server: string, user: string) => `${PREFIX}${server} ${user} `;
const pending = async (key: string) => (await chrome.storage.local.get(key))[key] as Pending | undefined;
const keys = async (prefix: string) => (await chrome.storage.local.getKeys()).filter((key) => key.startsWith(prefix));

export const forPage = ({ id, quote, note, color, anchor }: Highlight): PageHighlight => ({
  id, quote, note, color,
  around: anchor ? { start: anchor.start, prefix: anchor.prefix, suffix: anchor.suffix } : null,
});

export async function account(to: Connection): Promise<string | undefined> {
  if (to.userId) return to.userId;
  const who = await settle<User>(apiOf(to).GET('/api/v1/me'), USER);
  return who.ok && who.data.username === to.username ? who.data.id : undefined;
}

export async function waiting(to: Connection): Promise<number> {
  return to.userId ? (await keys(prefixFor(to.server, to.userId))).length : 0;
}

// Keep the recovery file useful without disclosing surrounding text, URLs or connection details.
export async function recoveryCopy(to: Connection) {
  if (!to.userId) return [];
  const names = await keys(prefixFor(to.server, to.userId));
  const items = await chrome.storage.local.get(names);
  if ((await connection())?.token !== to.token) return [];
  return Object.values(items as Record<string, Pending>).map(({ edit }) => {
    const { quote, color, note, remove } = edit;
    return remove ? { quote, remove } : { quote, color, note };
  });
}

async function link(to: Connection, { url, id, at }: Exclude<Target, string>): Promise<string | Refusal> {
  const result = await settle<Document>(apiOf(to).PUT('/api/v1/documents/{id}', {
    params: { path: { id } }, body: { url, at },
  }), { id: 'string' });
  return result.ok ? result.data.id : problem(result.failure);
}

async function send(to: Connection, item: Pending, savePage?: SavePage): Promise<Result> {
  const { edit } = item;
  const api = apiOf(to);
  const { id, at, quote, around, color, previousColor, colorAt, note, from } = edit;
  const params = { path: { id } };
  if (edit.remove) {
    const deleted = await settle<undefined>(api.DELETE('/api/v1/highlights/{id}', { params }), 'nothing');
    return deleted.ok || isNotFound(deleted.failure) ? { ok: true, highlight: null } : problem(deleted.failure);
  }
  const document = typeof item.document === 'string' ? item.document : await (savePage ? savePage() : link(to, item.document));
  if (typeof document !== 'string') return document;
  // Offsets on the live page do not apply to the saved copy. Ask Doppio to locate the words.
  const anchor = { content_id: 0, start: 0, end: 0, prefix: around?.prefix ?? '', suffix: around?.suffix ?? '' };
  const create = (id: string) => settle<Highlight>(api.PUT('/api/v1/highlights/{id}', {
    params: { path: { id } }, body: { document_id: document, quote, anchor, color, note, at },
  }), { id: 'string', quote: 'string' });
  const patch = (id: string, ink: boolean, text: boolean) => settle<Highlight>(api.PATCH('/api/v1/highlights/{id}', {
    params: { path: { id } }, body: {
      at: colorAt, color: ink ? color : undefined, note: text ? note : undefined, note_was: text ? from : undefined,
    },
  }), { id: 'string', quote: 'string' });

  let result = previousColor === null ? await create(id) : await patch(id, color !== previousColor, note !== from);
  if (!result.ok && isNotFound(result.failure)) {
    const there = await settle<Document>(api.GET('/api/v1/documents/{id}', { params: { path: { id: document } } }));
    if (!there.ok) return isNotFound(there.failure) ? changed : problem(there.failure);
    // An edited note outlives a deletion. The same replacement id survives a lost reply.
    if (!note || note === from || edit.slot === id) return problem(result.failure);
    result = await create(edit.slot);
  }
  if (!result.ok) return problem(result.failure);
  // A repeated PUT returns the first copy even if the note changed while its reply was lost.
  if (previousColor === null || result.data.id !== id) {
    const ink = result.data.color !== color && colorAt > at;
    const text = note !== from && result.data.note !== note;
    if (ink || text) result = await patch(result.data.id, ink, text);
  }
  return result.ok ? { ok: true, highlight: forPage(result.data) } : problem(result.failure);
}

/** Preserve edits made while an earlier version was crossing the network. */
export function advance(edit: Edit, sent: Edit, stored: PageHighlight): void {
  edit.id = stored.id;
  edit.previousColor = stored.color;
  if (edit.color === sent.color) edit.color = stored.color;
  if (edit.note === sent.note) edit.note = edit.from = stored.note;
  else if (sent.note !== sent.from) edit.from = sent.note;
}

// A slow send must not hold up the next local write. Only acknowledge the revision we sent.
async function deliver(to: Connection, key: string, revision: number, savePage?: SavePage): Promise<Result> {
  return navigator.locks.request('send ' + key, async (): Promise<Result> => {
    const item = await pending(key);
    if (!item || item.edit.revision !== revision) return changed;
    if ((await connection())?.token !== to.token) return { ...changed, queued: true };
    const result = await send(to, item, savePage);
    if (!result.ok) {
      if (result.why !== 'gone') return { ...result, queued: true };
      // A deletion between a repeated PUT and its PATCH cannot acknowledge the newer note.
      const { note, from, remove } = item.edit;
      if (!remove && note && note !== from) {
        return { ok: false, why: 'refused', message: 'The highlight was deleted before the note could be saved.', queued: true };
      }
    }
    await navigator.locks.request(key, async () => {
      const latest = await pending(key);
      if (!latest) return;
      if (latest.edit.revision === revision) await chrome.storage.local.remove(key);
      else if (result.ok && result.highlight) {
        advance(latest.edit, item.edit, result.highlight);
        await chrome.storage.local.set({ [key]: latest });
      }
    });
    return result;
  });
}

// Installing and clearing the alarm must not race an edit arriving in a different tab.
function schedule() {
  return navigator.locks.request(ALARM, async () => {
    const alarm = await chrome.alarms.get(ALARM);
    const to = await connection();
    const active = to && (await keys(to.userId ? prefixFor(to.server, to.userId) : PREFIX + to.server + ' ')).length > 0;
    if (active && !alarm) await chrome.alarms.create(ALARM, { periodInMinutes: 1 });
    if (!active && alarm) await chrome.alarms.clear(ALARM);
  });
}

export async function enqueue(to: Connection, user: string, item: Pending, savePage: SavePage): Promise<Result> {
  const key = prefixFor(to.server, user) + item.edit.slot;
  const revision = item.edit.revision;
  await navigator.locks.request(key, async () => {
    const previous = await pending(key);
    if (previous && previous.edit.revision >= revision) return;
    await chrome.storage.local.set({ [key]: item });
  });
  await schedule();
  const sent = await deliver(to, key, revision, savePage);
  if (sent.ok || !sent.queued) await schedule();
  return sent;
}

async function drain() {
  if (!(await keys(PREFIX)).length) return;
  const to = await connection();
  if (!to) return;
  const user = await account(to);
  if (!user) return;
  const names = await keys(prefixFor(to.server, user));
  if (!names.length) return;
  for (const key of names) {
    const item = await pending(key);
    if (!item || (await connection())?.token !== to.token) continue;
    // A live editor knows what was typed since. Ask it to send the current version.
    const here = await chrome.tabs.sendMessage<boolean>(item.tabId, { retry: item.edit.slot } satisfies Order, { documentId: item.page }).catch(() => false);
    if (here) continue;
    const result = await deliver(to, key, item.edit.revision);
    if (!result.ok && ['unreachable', 'signed-out', 'read-only'].includes(result.why)) break;
  }
}

export async function retry() {
  await navigator.locks.request('retry-highlights', async () => {
    await schedule();
    await drain();
    await schedule();
  });
}

export function watchOutbox() {
  const run = () => void retry().catch(() => {});
  chrome.alarms.onAlarm.addListener(({ name }) => {
    if (name === ALARM) run();
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && 'connection' in changes) run();
  });
  chrome.runtime.onStartup.addListener(run);
  chrome.runtime.onInstalled.addListener(run);
}
