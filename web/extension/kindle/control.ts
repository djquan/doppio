import { connection } from '../connection.ts';
import { isKindleMessage, tellKindle, type KindleMessage } from './messages.ts';
import { notebookOf, type Site } from './sites.ts';
import { clearKindleProgress, clearKindleState, kindleState, ownerOf, setKindleProgress, setKindleState, type KindleState, type Outcome, type Stop } from './state.ts';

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

/** The part of Kindle that lives in the worker. Chrome ends and starts the worker as it likes. */
export function watchKindle() {
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (!isKindleMessage(message)) return;
    void hear(message, sender.url).finally(() => reply(undefined));
    return true;
  });
  // A listener that is not there when the worker starts hears nothing of what woke it.
  chrome.alarms?.onAlarm.addListener(onAlarm);
  chrome.permissions.onAdded.addListener(() => {
    if (chrome.alarms && !chrome.alarms.onAlarm.hasListener(onAlarm)) chrome.alarms.onAlarm.addListener(onAlarm);
  });
  // Starts the worker with the browser, and the worker picks up below.
  chrome.runtime.onStartup.addListener(() => {});
  void pickUp();
}

const onAlarm = ({ name }: { name: string }) => void (name === NAME && startIfDue());

async function hear(message: KindleMessage, from: string | undefined) {
  // What runs in a web page may only say that the page is there.
  if (message.kindle === 'visited') return visited();
  if (!from?.startsWith(chrome.runtime.getURL(''))) return;
  if (message.kindle === 'connect') await connect(message.site);
  else if (message.kindle === 'disconnect') await disconnect();
  else if (message.kindle === 'sync') await start(message.everything);
  else if (message.kindle === 'progress') await setKindleProgress(message.progress);
  else if (message.kindle === 'done') await done(message.outcome);
}

async function current(): Promise<KindleState | null> {
  const to = await connection();
  return to && kindleState(to);
}

async function connect(site: Site) {
  const to = await connection();
  if (!to) return;
  await setKindleState({ site, owner: ownerOf(to), connectedAt: Date.now(), nextAt: 0, last: null, syncedAt: null });
  await settleIn(site);
  await start(false);
}

async function pickUp() {
  const state = await current();
  if (!state) return;
  await settleIn(state.site);
  if (!starting && !(await isReading())) await clearKindleProgress();
}

/** Chrome can lose both of these, when it starts and when the extension gets a new version. */
async function settleIn(site: Site) {
  if (!(await chrome.alarms?.get(NAME))) await chrome.alarms?.create(NAME, { periodInMinutes: 60 });
  if (!(await chrome.scripting.getRegisteredContentScripts({ ids: [NAME] })).length)
    await chrome.scripting.registerContentScripts([{ id: NAME, matches: [`${notebookOf(site)}*`], js: ['kindle-visit.js'] }]);
}

export async function disconnect() {
  const state = await current();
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

let starting = false;

const isReading = async () => (await chrome.runtime.getContexts({ contextTypes: ['OFFSCREEN_DOCUMENT'] })).length > 0;

async function stopReading() {
  if (await isReading()) await chrome.offscreen.closeDocument();
  await clearKindleProgress();
}

async function start(everything: boolean) {
  if (starting) return;
  starting = true;
  try {
    await read(everything);
  } catch (e) {
    await clearKindleProgress();
    throw e;
  } finally {
    starting = false;
  }
}

async function read(everything: boolean) {
  const to = await connection();
  const state = to && (await kindleState(to));
  if (!to || !state || (await isReading())) return;
  const nothing = { books: 0, read: 0, added: 0, updated: 0, hidden: 0, failed: [] };
  if (!(await chrome.permissions.contains(access(state.site)))) return done({ ...nothing, at: Date.now(), stop: 'permission' });
  await sayWhoAsks(state.site);
  await setKindleProgress({ ...nothing, title: '', due: 0 });
  await chrome.offscreen.createDocument({ url: READER, reasons: ['DOM_PARSER'], justification: 'Reads the pages of the Kindle notebook.' });
  await tellKindle({ kindle: 'run', job: { site: state.site, to, everything } });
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

async function done(outcome: Outcome) {
  await stopReading();
  const state = await current();
  if (!state) return;
  const nextAt = outcome.at + (PASSING.includes(outcome.stop) ? HOUR : DAY);
  await setKindleState({ ...state, last: outcome, nextAt, syncedAt: outcome.stop ? state.syncedAt : outcome.at });
}
