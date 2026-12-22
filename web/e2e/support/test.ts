import { test as base, expect, type Page } from '@playwright/test';
import { startFixture, type Fixture } from './fixture.ts';
import { startDoppio, type RunningServer } from './server.ts';
import { PASSWORD } from './api.ts';

export { expect, PASSWORD };

/** Every test gets its own doppio on its own port and data directory. */
export const test = base.extend<{ doppio: RunningServer; fx: Fixture }>({
  fx: async ({}, use) => {
    const fx = await startFixture();
    await use(fx);
    await fx.stop();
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
  await page.goto(server.url);
  await page.getByLabel('Username').fill(username);
  await page.getByLabel('Password').fill(password);
  await page.getByRole('button', { name: 'Sign in' }).click();
}

export async function replicaNames(page: Page): Promise<string[]> {
  return page.evaluate(async () => (await indexedDB.databases()).map((d) => d.name!).filter((n) => n.startsWith('doppio-')).sort());
}

/** Wait until the service worker serves this page and holds the whole app. */
export async function installApp(page: Page) {
  await page.evaluate(() => navigator.serviceWorker.ready);
  await page.reload();
  await expect.poll(() => page.evaluate(() => !!navigator.serviceWorker.controller)).toBe(true);
}
