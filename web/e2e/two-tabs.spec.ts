import { invite, setupAdmin } from './support/api.ts';
import { expect, PASSWORD, replicaNames, signInThroughTheUi, test } from './support/test.ts';
import type { Page } from '@playwright/test';

const FIRST = 'The case for slow software that works offline';
const SAMS = 'An article only sam has';

async function signInAs(page: Page, username: string) {
  await page.getByLabel('Username').fill(username);
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
}

async function archiveFirst(page: Page) {
  await page.getByRole('listitem').filter({ hasText: FIRST }).hover();
  await page.getByRole('listitem').filter({ hasText: FIRST }).getByRole('button', { name: 'Archive' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Archived.' })).toBeVisible();
  await expect(page.getByRole('link', { name: FIRST })).toHaveCount(0);
}

async function signOutThroughTheUi(page: Page, url: string) {
  await page.goto(`${url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: /sign out/i }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
}

test('a tab left open for one person sends and stores nothing after another person signs in', async ({ page: a, context, fx }) => {
  // Tab A never hears from the other tab, like a frozen background tab, and has a change to send.
  await a.addInitScript(() => {
    const add = window.addEventListener.bind(window);
    window.addEventListener = (type: string, ...rest: unknown[]) => type !== 'storage' && add(type, ...(rest as [never]));
  });
  await signInThroughTheUi(a, fx, 'dan');
  await expect(a.getByRole('link', { name: FIRST })).toBeVisible();
  fx.library.sim.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
  await archiveFirst(a);
  await expect.poll(() => fx.library.sim.requests.filter((r) => r.startsWith('PATCH')).length).toBeGreaterThan(0);

  const b = await context.newPage();
  await b.goto(fx.url);
  await context.clearCookies();
  await b.reload();
  await expect(b.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
  await signInAs(b, 'sam');
  await expect(b.getByRole('link', { name: SAMS })).toBeVisible();
  await expect(b.getByText(FIRST)).toHaveCount(0);

  await a.evaluate(() => dispatchEvent(new Event('online')));
  await expect(a.getByRole('link', { name: SAMS })).toBeVisible();
  await expect(a.getByText(FIRST)).toHaveCount(0);
  await expect(a.getByText('This browser is now signed in as sam.')).toBeVisible();

  expect(fx.sams.sim.requests.filter((r) => !r.startsWith('GET'))).toEqual([]);
  const stored = await a.evaluate(async () => {
    const out: Record<string, string[]> = {};
    for (const { name } of (await indexedDB.databases()).filter((d) => d.name!.startsWith('doppio-'))) {
      out[name!.slice(-2)] = await new Promise<string[]>((ok) => {
        const open = indexedDB.open(name!);
        open.onsuccess = () => {
          const all = open.result.transaction('documents').objectStore('documents').getAll();
          all.onsuccess = () => (open.result.close(), ok(all.result.map((d: { title: string }) => d.title)));
        };
      });
    }
    return out;
  });
  expect(stored['10'], "dan's replica never takes sam's rows").not.toContain(SAMS);
  expect(stored['11']).toEqual([SAMS]);
});

test('the change that waited is sent when its own person signs in again', async ({ page: a, context, fx }) => {
  await signInThroughTheUi(a, fx, 'dan');
  await expect(a.getByRole('link', { name: FIRST })).toBeVisible();
  fx.library.sim.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
  await archiveFirst(a);
  await context.clearCookies();
  await a.reload();
  await signInAs(a, 'sam');
  await expect(a.getByRole('link', { name: SAMS })).toBeVisible();
  fx.library.sim.fault = () => 'none';
  await context.clearCookies();
  await a.reload();
  await signInAs(a, 'dan');
  await expect.poll(() => fx.library.sim.documents.get(fx.library.ids.first)!.value.location).toBe('archive');
});

test('the sign out warning counts a change that another tab made after the page was opened', async ({ page: a, context, fx }) => {
  await signInThroughTheUi(a, fx, 'dan');
  await expect(a.getByRole('link', { name: FIRST })).toBeVisible();
  await a.goto(`${fx.url}/#/settings/account`);
  await a.getByRole('button', { name: 'Sign out' }).click();
  await expect(a.getByRole('button', { name: 'Stay signed in' })).toBeVisible();
  const b = await context.newPage();
  await b.goto(fx.url);
  await expect(b.getByRole('link', { name: FIRST })).toBeVisible();
  fx.library.sim.fault = (req) => (req.method === 'GET' ? 'none' : 'server-error');
  await archiveFirst(b);
  await expect(a.getByText('1 change has not been sent yet.')).toBeVisible();
  await expect(a.getByRole('button', { name: 'Discard and sign out' })).toBeVisible();
});

test('signing out in one tab signs the other out, and signing in as someone else brings it along', async ({ page: a, context, doppio }) => {
  const admin = await setupAdmin(doppio.url, doppio.setupToken);
  const sam = await invite(doppio.url, admin, 'sam');
  await signInThroughTheUi(a, doppio, 'dan');
  await expect(a.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  const b = await context.newPage();
  await signOutThroughTheUi(b, doppio.url);
  await expect(a.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await expect.poll(() => replicaNames(b)).toEqual([]);

  await signInAs(b, 'sam');
  await expect(b.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(a.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await a.goto(`${doppio.url}/#/settings/account`);
  await expect(a.getByText('sam')).toBeVisible();
  expect(await replicaNames(a)).toEqual([`doppio-${sam.id}`]);
});
