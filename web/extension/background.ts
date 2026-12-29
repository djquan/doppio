import { retry, watchOutbox } from './outbox.ts';
import { settle } from '../src/api/client.ts';
import { apiOf, connection, libraryOf, type Connection } from './connection.ts';
import { watchKindle } from './kindle/control.ts';
import { isKindleMessage } from './kindle/messages.ts';
import type { Answer, OwnMessage, PageMessage, Refusal, Saved, SaveRequest } from './messages.ts';
import { answer, isOpen, letIn, shortcut, start, stop } from './pages.ts';
import { problem, read, save } from './save.ts';

// Only the extension's own pages may read the token.
void chrome.storage.local.setAccessLevel({ accessLevel: 'TRUSTED_CONTEXTS' });

async function savePage(to: Connection, request: SaveRequest): Promise<Saved> {
  const page = await read(request);
  const saved = await save(to, page, request);
  if (saved.ok && isOpen(page)) {
    const current = await connection();
    if (!current || libraryOf(current) !== libraryOf(to)) return saved;
    await letIn(to, request.tabId, page, saved.document.id);
    return { ...saved, highlighting: await start(request.tabId, page) };
  }
  if (saved.ok) return saved;
  // Seen when the popup is not there to say it. The popup takes it away.
  await chrome.action.setBadgeText({ tabId: request.tabId, text: '!' }).catch(() => {});
  return saved;
}

async function remove(to: Connection, document: string): Promise<Answer<object>> {
  const res = await settle<undefined>(apiOf(to).DELETE('/api/v1/documents/{id}', { params: { path: { id: document } } }), 'nothing');
  if (!res.ok) return problem(res.failure);
  await stop(document);
  return { ok: true };
}

/** The work is done here and not in the popup, because the popup is gone as soon as it loses focus. */
async function obey(message: OwnMessage): Promise<unknown> {
  if (message.kind === 'disconnect') return stop();
  const to = await connection();
  if (!to || libraryOf(to) !== message.library) {
    return { ok: false, why: 'refused', message: 'The connected account changed. Close this popup and open it again.' } satisfies Refusal;
  }
  if (message.kind === 'retry') return retry();
  if (message.kind === 'save') return savePage(to, message);
  if (message.kind === 'remove') return remove(to, message.document);
}

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (isKindleMessage(message)) return;
  const work = sender.origin === location.origin ? obey(message as OwnMessage) : answer(message as PageMessage, sender);
  void work.catch((e): Refusal => ({ ok: false, why: 'refused', message: String(e) })).then(reply);
  return true;
});

chrome.commands.onCommand.addListener((command, tab) => {
  if (command === 'highlight') void shortcut(tab);
});

watchKindle();
watchOutbox();

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === 'install') void chrome.runtime.openOptionsPage();
});
