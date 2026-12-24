import { connection } from '../connection.ts';
import { isKindleMessage, type KindleMessage } from './messages.ts';
import { notebookOf, type Site } from './sites.ts';
import {
  anyKindleReading,
  anyKindleState,
  clearKindleReading,
  clearKindleState,
  kindleReading,
  kindleState,
  ownerOf,
  setKindleReading,
  setKindleState,
  type KindleState,
  type Outcome,
  type Reading,
  type Stop,
} from './state.ts';

const NAME = 'kindle';
const READER = 'kindle/reader.html';
const RULE = 1;
const HOUR = 60 * 60 * 1000;
const DAY = 24 * HOUR;
/** Nothing is wrong with the sign-in or the page, so it is worth trying again soon. */
const PASSING: readonly (Stop | null)[] = ['doppio-unreachable', 'amazon-unreachable'];

/** Chrome gives these without asking. Only the address is a question to the person. */
const access = (site: Site) => ({ permissions: ['alarms', 'offscreen'], origins: [`${site}/*`] });

/** Chrome asks the person. It only does so right after a click, so nothing may come before this. */
export const mayReadKindle = (site: Site) => chrome.permissions.request(access(site));

let turn: Promise<unknown> = Promise.resolve();
/** One thing after the other, so that a disconnect cannot meet a start halfway. */
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const mine = turn.then(work);
  turn = mine.catch(() => {});
  return mine;
}

/** The part of Kindle that lives in the worker. Chrome ends and starts the worker as it likes. */
export function watchKindle() {
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (!isKindleMessage(message)) return;
    void inTurn(() => hear(message, sender.url)).then(reply, () => reply(null));
    return true;
  });
  // A listener that is not there when the worker starts hears nothing of what woke it.
  chrome.alarms?.onAlarm.addListener(onAlarm);
  chrome.permissions.onAdded.addListener(() => {
    if (chrome.alarms && !chrome.alarms.onAlarm.hasListener(onAlarm)) chrome.alarms.onAlarm.addListener(onAlarm);
  });
  // Starts the worker with the browser, and the worker picks up below.
  chrome.runtime.onStartup.addListener(() => {});
  void inTurn(pickUp);
}

const onAlarm = ({ name }: { name: string }) => void (name === NAME && inTurn(startIfDue));

async function hear(message: KindleMessage, from: string | undefined): Promise<Reading | null | void> {
  // What runs in a web page may only say that the page is there.
  if (message.kindle === 'visited') return visited();
  if (!from?.startsWith(chrome.runtime.getURL(''))) return;
  if (message.kindle === 'connect') return connect(message.site, message.owner);
  if (message.kindle === 'disconnect') return disconnect();
  if (message.kindle === 'sync') return start(message.everything);
  if (message.kindle === 'opened') return pickUp();
  const reading = await anyKindleReading();
  if (message.kindle === 'ready') return reading;
  if (reading?.id !== message.id) return;
  if (message.kindle === 'progress') return setKindleReading({ ...reading, progress: message.progress, at: Date.now() });
  await record(message.outcome, reading.job.to.token);
  await stopReading();
}

async function current(): Promise<KindleState | null> {
  const to = await connection();
  return to && kindleState(to);
}

async function connect(site: Site, owner: string) {
  const to = await connection();
  if (!to || ownerOf(to) !== owner) return;
  await stopReading();
  await chrome.scripting.unregisterContentScripts({ ids: [NAME] }).catch(() => {});
  await setKindleState({ site, owner: ownerOf(to), connectedAt: Date.now(), nextAt: 0, last: null, syncedAt: null });
  await settleIn(site);
  await start(false);
}

/** After Chrome ended the worker, or the person opened the settings. */
async function pickUp() {
  const [to, state] = [await connection(), await anyKindleState()];
  if (!to || !state) return;
  if (state.owner !== ownerOf(to)) return disconnect();
  await settleIn(state.site);
  await startIfDue();
}

/** Chrome can lose both of these, when it starts and when the extension gets a new version. */
async function settleIn(site: Site) {
  if (!(await chrome.alarms?.get(NAME))) await chrome.alarms?.create(NAME, { periodInMinutes: 60 });
  if (!(await chrome.scripting.getRegisteredContentScripts({ ids: [NAME] })).length)
    await chrome.scripting.registerContentScripts([{ id: NAME, matches: [`${notebookOf(site)}*`], js: ['kindle-visit.js'] }]);
}

async function disconnect() {
  const state = await anyKindleState();
  await stopReading();
  await clearKindleState();
  await chrome.alarms?.clear(NAME);
  await chrome.scripting.unregisterContentScripts({ ids: [NAME] }).catch(() => {});
  if (state) await chrome.permissions.remove(access(state.site)).catch(() => false);
}

async function visited() {
  const why = (await current())?.last?.stop;
  if (why === 'sign-in' || why === 'check') await start(false);
  else await startIfDue();
}

async function startIfDue() {
  const state = await current();
  if (state && Date.now() >= state.nextAt) await start(false);
}

const hasPage = async () => (await chrome.runtime.getContexts({ contextTypes: ['OFFSCREEN_DOCUMENT'] })).length > 0;

async function stopReading() {
  await clearKindleReading();
  if (await hasPage()) await chrome.offscreen.closeDocument();
}

async function start(everything: boolean) {
  const to = await connection();
  const state = to && (await kindleState(to));
  if (!to || !state || ((await kindleReading()) && (await hasPage()))) return;
  await stopReading();
  const { site, last } = state;
  const nothing = { books: 0, read: 0, added: 0, updated: 0, hidden: 0, failed: last?.failed ?? [] };
  if (!(await chrome.permissions.contains(access(site)))) return record({ ...nothing, at: Date.now(), stop: 'permission' }, to.token);
  // If this one dies without a word, the next does not follow at once.
  await setKindleState({ ...state, nextAt: Date.now() + HOUR });
  await sayWhoAsks(site);
  const job = { site, to, everything, failed: nothing.failed };
  await setKindleReading({ id: crypto.randomUUID(), job, progress: { ...nothing, title: '', nth: 0, due: 0 }, at: Date.now() });
  await chrome.offscreen.createDocument({ url: READER, reasons: ['DOM_PARSER'], justification: 'Reads the pages of the Kindle notebook.' });
}

/** Amazon wants software that acts for a person to give its name. The person's own visits stay as they are. */
const sayWhoAsks = (site: Site) =>
  chrome.declarativeNetRequest.updateSessionRules({
    removeRuleIds: [RULE],
    addRules: [
      {
        id: RULE,
        action: { type: 'modifyHeaders', requestHeaders: [{ header: 'user-agent', operation: 'set', value: `${navigator.userAgent} Agent/Doppio` }] },
        condition: { urlFilter: `|${site}/`, initiatorDomains: [chrome.runtime.id], resourceTypes: ['xmlhttprequest'] },
      },
    ],
  });

/** What a sync with another token found says nothing about the connection there is now. */
async function record(outcome: Outcome, token: string) {
  const [to, state] = [await connection(), await current()];
  if (!state || to?.token !== token) return;
  const nextAt = outcome.at + (PASSING.includes(outcome.stop) ? HOUR : DAY);
  await setKindleState({ ...state, last: outcome, nextAt, syncedAt: outcome.stop ? state.syncedAt : outcome.at });
}
