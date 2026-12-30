import { test as base, expect, type Locator, type Page } from '@playwright/test';
import type { OutboxEntry } from '../../src/replica/db.ts';
import { startFixture, type Fixture } from './fixture.ts';
import { startMailroom, type Mailroom } from './mail.ts';
import { startDoppio, type RunningServer } from './server.ts';
import { PASSWORD } from './api.ts';

export { expect, PASSWORD };

/** Every test gets its own doppio on its own port and data directory. */
export const test = base.extend<{ doppio: RunningServer; mailroom: Mailroom; fx: Fixture }>({
  fx: async ({}, use) => {
    const fx = await startFixture();
    await use(fx);
    await fx.stop();
  },
  mailroom: async ({}, use) => {
    const mailroom = await startMailroom();
    await use(mailroom);
    await mailroom.stop();
  },
  doppio: async ({}, use) => {
    const server = await startDoppio();
    await use(server);
    await server.stop();
  },
});

export async function setupThroughTheUi(page: Page, server: RunningServer, username = 'dan') {
  await page.goto(server.url);
  await page.getByLabel('Setup token').fill(server.setupToken);
  await page.getByLabel('Username').fill(username);
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Create the first account' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
}

export async function signInThroughTheUi(page: Page, server: { url: string }, username: string, password = PASSWORD) {
  await submitSignIn(page, server, username, password);
  // A test that navigates sooner can lose its destination to the sign-in redirect.
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
}

export async function submitSignIn(page: Page, server: { url: string }, username: string, password: string) {
  await page.goto(server.url);
  await page.getByLabel('Username').fill(username);
  await page.getByLabel('Password').fill(password);
  await page.getByRole('button', { name: 'Sign in' }).click();
}

export async function signOutThroughTheUi(page: Page, url: string) {
  await page.goto(`${url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: /sign out/i }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
}

/** Drag a finger sideways over an element, starting in its middle. */
export async function swipeOver(page: Page, target: Locator, dx: number) {
  await target.scrollIntoViewIfNeeded();
  const box = (await target.boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  const cdp = await page.context().newCDPSession(page);
  const at = (type: 'touchStart' | 'touchMove', by: number) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: [{ x: x + by, y }] });
  await at('touchStart', 0);
  for (let i = 1; i <= 8; i++) await at('touchMove', (dx * i) / 8);
  await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await cdp.detach();
}

export async function replicaNames(page: Page): Promise<string[]> {
  return page.evaluate(async () => (await indexedDB.databases()).map((d) => d.name!).filter((n) => n.startsWith('doppio-')).sort());
}

/** Finish one last local write when the other tab asks to remove the library. */
export async function recoverOnClose(page: Page, url: string) {
  await page.goto(`${url}/icon.svg`);
  const [name] = await replicaNames(page);
  if (!name) throw new Error('Expected an existing library');
  await page.evaluate((name) => new Promise<void>((resolve, reject) => {
    const request = indexedDB.open(name);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      db.onversionchange = () => {
        const tx = db.transaction('recovered', 'readwrite');
        tx.objectStore('recovered').add({ title: 'Crossing', quote: 'Last ferry', note: 'Keep this', color: 'green', tags: [] });
        tx.oncomplete = () => { document.title = 'Passage stored'; };
        db.close();
      };
      resolve();
    };
  }), name);
}

/** Wait until the service worker serves this page and holds the whole app. */
export async function installApp(page: Page) {
  await page.evaluate(() => navigator.serviceWorker.ready);
  await page.reload();
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
}

export const outboxCount = (page: Page, type?: OutboxEntry['op']['type']) =>
  page.evaluate(async (type) => {
    const dbs = (await indexedDB.databases()).filter((d) => d.name!.startsWith('doppio-'));
    return new Promise<number>((ok, fail) => {
      const open = indexedDB.open(dbs[0]!.name!);
      open.onerror = () => fail(open.error);
      open.onsuccess = () => {
        const store = open.result.transaction('outbox').objectStore('outbox');
        if (type) {
          const rows: IDBRequest<OutboxEntry[]> = store.getAll();
          rows.onsuccess = () => ok(rows.result.filter((row) => row.op.type === type).length);
          rows.onerror = () => fail(rows.error);
          open.result.close();
          return;
        }
        const req = store.count();
        open.result.close();
        req.onsuccess = () => ok(req.result);
        req.onerror = () => fail(req.error);
      };
    });
  }, type);

/** How many article bodies this device holds. */
export async function bodiesStored(page: Page, id?: string): Promise<number> {
  return page.evaluate(async (id) => {
    const { name } = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
    return new Promise<number>((ok) => {
      const open = indexedDB.open(name!);
      open.onsuccess = () => {
        const n = open.result.transaction('content').objectStore('content').count(id);
        n.onsuccess = () => (open.result.close(), ok(n.result));
      };
    });
  }, id);
}
