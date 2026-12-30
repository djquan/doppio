import { cpSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { VERSION } from '../src/replica/db.ts';
import { startDoppio, type RunningServer } from './support/server.ts';
import type { Page } from '@playwright/test';
import { expect, installApp, recoverOnClose, replicaNames, setupThroughTheUi, test as base } from './support/test.ts';

/** Put a build in place of the running one that differs in its page, as a release does. */
function publish(webDir: string, title: string) {
  const edit = (file: string, from: RegExp, to: string) => {
    const path = join(webDir, file);
    const text = readFileSync(path, 'utf8');
    expect(text).toMatch(from);
    writeFileSync(path, text.replace(from, to));
  };
  edit('index.html', /<title>[^<]*<\/title>/, `<title>${title}</title>`);
  edit('sw.js', /(url:"index\.html",revision:")[^"]*/, `$1${title}`);
}

const test = base.extend<{ server: RunningServer & { release(title: string): void; withhold(file: string): () => void } }>({
  server: async ({}, use) => {
    const webDir = mkdtempSync(join(tmpdir(), 'doppio-web-'));
    cpSync(resolve(import.meta.dirname, '../dist'), webDir, { recursive: true });
    const server = await startDoppio({ webDir });
    try {
      await use({
        ...server,
        release: (title) => publish(webDir, title),
        withhold(file) {
          const path = join(webDir, file);
          renameSync(path, path + '.held');
          return () => renameSync(path + '.held', path);
        },
      });
    } finally {
      await server.stop();
      rmSync(webDir, { recursive: true, force: true });
    }
  },
});

for (const file of ['sw.js', 'icon-maskable-512.png']) {
  test(`offline reading becomes available after the first install misses ${file}`, async ({ page, context, server }) => {
    const restore = server.withhold(file);
    const missed = context.waitForEvent('response', (r) => new URL(r.url()).pathname === '/' + file && r.status() === 404);
    await setupThroughTheUi(page, server);
    await missed;
    restore();
    await expect.poll(() => page.evaluate(async () => !!(await navigator.serviceWorker.getRegistration())?.active), { timeout: 15_000 }).toBe(true);
    await context.setOffline(true);
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  });
}

test('an installed app offers an update, and takes it without losing a change that waits', async ({ page, context, server }) => {
  await setupThroughTheUi(page, server);
  await installApp(page);
  const prompt = page.getByText('A new version of Doppio is ready.');

  await context.route('**/api/v1/documents/*', (route) => route.abort());
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill('https://example.org/saved-before-the-update');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByText('example.org').first()).toBeVisible();

  server.release('doppio-next');
  await page.reload();
  await expect(prompt).toBeVisible();
  expect(await page.title(), 'the old version runs until the person agrees').not.toBe('doppio-next');

  await page.getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => page.title()).toBe('doppio-next');
  await expect(prompt).toHaveCount(0);
  await expect(page.getByText('example.org').first()).toBeVisible();

  await context.unroute('**/api/v1/documents/*');
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect
    .poll(async () => (await (await page.request.get(`${server.url}/api/v1/documents`)).json()).documents.length)
    .toBe(1);
});

test('an app that stays open looks for an update by itself', async ({ page, server }) => {
  await page.clock.install();
  await setupThroughTheUi(page, server);
  await page.evaluate(() => navigator.serviceWorker.ready);
  server.release('doppio-next');
  await page.clock.runFor('01:00:05');
  await expect(page.getByText('A new version of Doppio is ready.')).toBeVisible();
  await page.getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => page.title()).toBe('doppio-next');
});

/** The library as a later version leaves it, seen from an address without the app. */
async function openWithLaterVersion(page: Page, url: string) {
  const [name] = await replicaNames(page);
  await page.goto(`${url}/icon.svg`);
  await page.evaluate(
    ({ name, version }) =>
      new Promise<void>((ok, fail) => {
        const req = indexedDB.open(name!, version);
        req.onsuccess = () => (req.result.close(), ok());
        req.onerror = () => fail(req.error);
      }),
    { name, version: VERSION + 1 },
  );
  await page.goto(url);
}

async function saveWithoutTheServer(page: Page) {
  await page.context().route('**/api/v1/documents/*', (route) => route.abort());
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill('https://example.org/unsent');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByText('example.org').first()).toBeVisible();
}

test('an app that is older than its library takes the update from the screen that says so', async ({ page, server }) => {
  await setupThroughTheUi(page, server);
  await installApp(page);
  await openWithLaterVersion(page, server.url);
  await expect(page.getByRole('heading', { name: 'This page is older than your library' })).toBeVisible();
  server.release('doppio-next');
  await page.getByRole('button', { name: 'Try again' }).click();
  await page.getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => page.title()).toBe('doppio-next');
});

test('an app that is older than its library can start over, and says what that loses', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await saveWithoutTheServer(page);
  await openWithLaterVersion(page, doppio.url);
  await page.getByRole('button', { name: 'Use this version instead' }).click();
  await expect(page.getByText('1 change made here never reached the server and will be lost.')).toBeVisible();
  await page.getByRole('button', { name: 'Delete this copy and download again' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'This page is older than your library' })).toHaveCount(0);
  await expect(page.getByText('example.org')).toHaveCount(0);
});

test('starting over asks again if a different tab recovered a highlight after the warning', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await openWithLaterVersion(page, doppio.url);
  await page.getByRole('button', { name: 'Use this version instead' }).click();
  await expect(page.getByText('Everything made here has reached the server.')).toBeVisible();

  const other = await context.newPage();
  await other.goto(`${doppio.url}/icon.svg`);
  const [name] = await replicaNames(other);
  if (!name) throw new Error('Expected a library');
  const recover = (quote: string) => other.evaluate(({ name, quote }) => new Promise<void>((resolve, reject) => {
    const request = indexedDB.open(name);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const tx = request.result.transaction('recovered', 'readwrite');
      tx.oncomplete = () => resolve();
      tx.onabort = () => reject(tx.error);
      const store = tx.objectStore('recovered');
      store.clear();
      store.add({ title: 'Fog', quote, note: '', tags: [], color: 'green' });
      request.result.close();
    };
  }), { name, quote });
  const reset = page.getByRole('button', { name: 'Delete this copy and download again' });
  await recover('First passage');
  await reset.click();
  await expect(page.getByText('1 change made here never reached the server and will be lost.')).toBeVisible();
  await recover('A different passage');
  await reset.click();
  await expect(page.getByText('The local copy changed. Check the warning again.')).toBeVisible();
  await page.reload();
  await page.getByRole('button', { name: 'Use this version instead' }).click();
  await expect(page.getByText('1 change made here never reached the server and will be lost.')).toBeVisible();
  await reset.click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
});

test('starting over preserves a passage saved while another tab closes its library', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await openWithLaterVersion(page, doppio.url);
  await page.getByRole('button', { name: 'Use this version instead' }).click();
  await expect(page.getByText('Everything made here has reached the server.')).toBeVisible();
  const other = await context.newPage();
  await recoverOnClose(other, doppio.url);
  await page.getByRole('button', { name: 'Delete this copy and download again' }).click();
  await expect(other).toHaveTitle('Passage stored');
  await expect(page.getByText('1 change made here never reached the server and will be lost.')).toBeVisible();
  await page.reload();
  await page.getByRole('button', { name: 'Use this version instead' }).click();
  await expect(page.getByText('1 change made here never reached the server and will be lost.')).toBeVisible();
});

test('checking for unsent changes after another tab removed the library still lets it open', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await openWithLaterVersion(page, doppio.url);
  const check = page.getByRole('button', { name: 'Use this version instead' });
  await expect(check).toBeVisible();
  const [name] = await replicaNames(page);
  if (!name) throw new Error('Expected a library');
  await page.evaluate((name) => new Promise<void>((resolve, reject) => {
    const request = indexedDB.deleteDatabase(name);
    request.onsuccess = () => resolve();
    request.onerror = () => reject(request.error);
  }), name);
  await check.click();
  await expect(page.getByText('Everything made here has reached the server.')).toBeVisible();
  expect(await replicaNames(page)).toEqual([]);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
});

test('deferring two updates still lets a reader take the third', async ({ page, server }) => {
  await setupThroughTheUi(page, server);
  await installApp(page);
  const prompt = page.locator('.update');
  for (const title of ['one', 'two', 'three']) {
    server.release(title);
    await page.evaluate(async () => { await (await navigator.serviceWorker.ready).update(); });
    await expect(prompt).toBeVisible();
    if (title !== 'three') {
      await prompt.getByRole('button', { name: 'Later' }).click();
      await expect(prompt).toBeHidden();
    }
  }
  await prompt.getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => page.title()).toBe('three');
});

test('accepting an update in one tab leaves an unfinished save in the other', async ({ page, context, server }) => {
  await setupThroughTheUi(page, server);
  await installApp(page);
  const other = await context.newPage();
  await other.goto(server.url);
  await other.getByRole('button', { name: 'Save a link' }).first().click();
  const address = other.getByPlaceholder('https://');
  await address.fill('https://example.org/unfinished');
  server.release('doppio-next');
  await page.evaluate(async () => { await (await navigator.serviceWorker.ready).update(); });
  await expect(other.locator('.update')).toBeAttached();
  await page.locator('.update').getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => page.title()).toBe('doppio-next');
  await expect(address).toHaveValue('https://example.org/unfinished');
  await address.press('Escape');
  await other.locator('.update').getByRole('button', { name: 'Reload' }).click();
  await expect.poll(() => other.title()).toBe('doppio-next');
});
