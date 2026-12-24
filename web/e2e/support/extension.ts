import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { chromium, expect, type BrowserContext, type CDPSession, type Page } from '@playwright/test';
import { launchOptions } from '../../playwright.config.ts';
import { authed, type Account } from './api.ts';

const zip = resolve(import.meta.dirname, '../../dist/doppio-extension.zip');

/** The small window under the toolbar button. Playwright does not see it as a page. */
export interface Popup {
  text(): Promise<string>;
  /** Press what has this name, as `getByRole` would find it. */
  press(name: string): Promise<void>;
  run<T>(script: string): Promise<T>;
  /** Any command of the DevTools protocol, for this window. */
  call(method: string, params?: object): Promise<any>;
  close(): Promise<void>;
}

export interface Extension {
  context: BrowserContext;
  id: string;
  options: string;
  /** Press the button in the toolbar while this page is in front. */
  pressOn(page: Page): Promise<Popup>;
  /**
   * What Chrome does when Alt+Shift+H is pressed on this page. DevTools cannot press a key that the
   * browser itself listens to, so the site must be one of the servers that are allowed from the start.
   */
  shortcutOn(page: Page): Promise<void>;
  /** The popup that is open or about to. */
  popup(): Promise<Popup>;
  /** What an update of the extension's folder and the reload button in chrome://extensions do. */
  reload(): Promise<void>;
  /** Run this where the extension's own script on a page runs, out of reach of the page. */
  besideThe(page: Page, script: string): Promise<any>;
  badge(page: Page): Promise<string>;
  /** Run this in the worker, which can do everything that the extension may. */
  inWorker<T>(work: () => Promise<T>): Promise<T>;
  stop(): Promise<void>;
}

/**
 * Chrome with the extension that people download. Chrome's own question whether the extension may
 * reach Doppio cannot be answered from a test, so these servers are allowed from the start. Pages
 * to save must be on `localhost`, where only the press of the button lets the extension in.
 */
export const startExtension = (...servers: string[]) => startExtensionWith([], servers);

/** The same, in a Chrome that is started with these switches too. */
export async function startExtensionWith(args: string[], servers: string[]): Promise<Extension> {
  const home = mkdtempSync(join(tmpdir(), 'doppio-extension-'));
  execFileSync('unzip', ['-q', zip, '-d', home]);
  const path = join(home, 'doppio-extension');
  const manifest = JSON.parse(readFileSync(join(path, 'manifest.json'), 'utf8'));
  writeFileSync(join(path, 'manifest.json'), JSON.stringify({ ...manifest, host_permissions: servers.map((server) => `${server}/*`) }));

  const context = await chromium.launchPersistentContext(join(home, 'profile'), {
    ...launchOptions,
    ignoreDefaultArgs: ['--disable-extensions', '--disable-back-forward-cache'],
    args: ['--enable-unsafe-extension-debugging', ...args],
  });
  const cdp = await context.browser()!.newBrowserCDPSession();
  const send = cdp.send.bind(cdp) as (method: string, params?: object) => Promise<any>;
  const { id } = await send('Extensions.loadUnpacked', { path });
  // A new extension opens its settings, which could otherwise take a tab from the test.
  const options = `chrome-extension://${id}/options.html`;
  await expect.poll(() => context.pages().map((page) => page.url())).toContain(options);
  const targets = async (type: string): Promise<{ targetId: string; url: string }[]> =>
    (await send('Target.getTargets', { filter: [{ type }] })).targetInfos;
  const popupUrl = `chrome-extension://${id}/popup.html`;

  const popup = () => openPopup(cdp, send, async () => (await targets('page')).find((t) => t.url === popupUrl)?.targetId);
  const worker = async () => context.serviceWorkers().find((w) => w.url().includes(id)) ?? (await context.waitForEvent('serviceworker'));
  return {
    context,
    id,
    options,
    async pressOn(page) {
      await page.bringToFront();
      const tab = (await targets('tab')).find((t) => t.url === page.url())!;
      await send('Extensions.triggerAction', { id, targetId: tab.targetId });
      return popup();
    },
    popup,
    async reload() {
      await send('Extensions.loadUnpacked', { path });
    },
    async shortcutOn(page) {
      await page.bringToFront();
      await (await worker()).evaluate(async () => {
        const { tabs, commands } = (globalThis as any).chrome;
        const [tab] = await tabs.query({ active: true, lastFocusedWindow: true });
        commands.onCommand.dispatch('highlight', tab);
      });
    },
    async besideThe(page, script) {
      const session = await context.newCDPSession(page);
      const worlds: { id: number; origin: string }[] = [];
      session.on('Runtime.executionContextCreated', ({ context }) => worlds.push(context));
      await session.send('Runtime.enable');
      const world = worlds.findLast(({ origin }) => origin === `chrome-extension://${id}`);
      if (!world) throw new Error('the extension has no script on this page');
      const { result, exceptionDetails } = await session.send('Runtime.evaluate', { contextId: world.id, expression: script, awaitPromise: true, returnByValue: true });
      await session.detach();
      if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails));
      return result.value;
    },
    async inWorker(work) {
      return (await worker()).evaluate(work);
    },
    async badge(page) {
      await page.bringToFront();
      return (await worker()).evaluate(async () => {
        const { tabs, action } = (globalThis as any).chrome;
        const [tab] = await tabs.query({ active: true, lastFocusedWindow: true });
        return action.getBadgeText({ tabId: tab.id });
      });
    },
    async stop() {
      await context.close();
      rmSync(home, { recursive: true, force: true });
    },
  };
}

async function openPopup(cdp: CDPSession, send: (method: string, params?: object) => Promise<any>, find: () => Promise<string | undefined>): Promise<Popup> {
  let targetId: string | undefined;
  for (let i = 0; i < 100 && !(targetId = await find()); i++) await new Promise((ok) => setTimeout(ok, 50));
  if (!targetId) throw new Error('the popup did not open');
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: false });
  let last = 0;
  const call = (method: string, params: object = {}): Promise<any> =>
    new Promise((ok, fail) => {
      const id = ++last;
      const heard = (e: { sessionId: string; message: string }) => {
        const answer = JSON.parse(e.message);
        if (e.sessionId !== sessionId || answer.id !== id) return;
        cdp.off('Target.receivedMessageFromTarget', heard);
        if (answer.error) fail(new Error(JSON.stringify(answer.error)));
        else ok(answer.result);
      };
      cdp.on('Target.receivedMessageFromTarget', heard);
      send('Target.sendMessageToTarget', { sessionId, message: JSON.stringify({ id, method, params }) }).catch(fail);
    });
  const run = async <T>(expression: string): Promise<T> => {
    const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true });
    if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails));
    return result.value;
  };
  return {
    call,
    run,
    text: () => run("document.body?.innerText ?? ''"),
    press: (name) =>
      run(`(() => {
        const named = [...document.querySelectorAll('button, a, label')].find((el) => (el.getAttribute('aria-label') ?? el.innerText).trim() === ${JSON.stringify(name)});
        if (!named) throw new Error('nothing is called ' + ${JSON.stringify(name)});
        named.click();
      })()`),
    close: () => send('Target.closeTarget', { targetId }).then(() => {}),
  };
}

export async function connect(ext: Extension, url: string, token: string) {
  const page = await ext.context.newPage();
  await page.goto(ext.options);
  await page.getByLabel('Address of your Doppio').fill(url);
  await page.getByLabel('API token').fill(token);
  await page.getByRole('button', { name: 'Connect' }).click();
  return page;
}
export async function connected(ext: Extension, url: string, who: Account) {
  const page = await connect(ext, url, who.token);
  await expect(page.getByRole('heading', { name: 'Connected as dan' })).toBeVisible();
  await page.close();
}
export const library = async (url: string, who: Account) => (await authed(url, who).get('/documents')).documents as any[];
