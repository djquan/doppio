import type { Page } from '@playwright/test';
import type { Library } from './support/library.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';

const images = (page: Page) =>
  page.evaluate(async () => {
    const cache = await caches.open('doppio-images');
    return (await cache.keys()).map((r) => r.url.split('/').at(-1)!).sort();
  });
const illustrate = ({ contents, ids }: Library, ...names: string[]) => {
  const html = contents.get(ids.first)?.html ?? '<p>Only sam.</p>';
  contents.set(ids.first, { content_id: 1, html: html + names.map((n) => `<p><img src="/api/v1/images/sig/${n}" alt="${n}"></p>`).join('') });
};
const syncNow = (page: Page) => page.evaluate(() => dispatchEvent(new Event('online')));

test('images are there offline after the very first visit', async ({ page, fx }) => {
  illustrate(fx.library, 'pic');
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await expect.poll(() => images(page)).toEqual(['pic']);
  await page.evaluate(() => navigator.serviceWorker.ready);
  await fx.down();
  await page.reload();
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => page.getByAltText('pic').evaluate((el: HTMLImageElement) => el.naturalWidth)).toBeGreaterThan(0);
});

test('an image that did not arrive is fetched at a later sync, and a page is never kept in its place', async ({ page, fx }) => {
  illustrate(fx.library, 'pic');
  fx.images = 'cut';
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await expect.poll(() => bodiesStored(page)).toBeGreaterThan(4);
  await installApp(page);
  expect(await images(page)).toEqual([]);
  fx.images = 'page';
  await syncNow(page);
  await page.waitForTimeout(500);
  expect(await images(page)).toEqual([]);
  fx.images = 'ok';
  await syncNow(page);
  await expect.poll(() => images(page)).toEqual(['pic']);
});

test('signing out keeps the images of the other person who reads in this browser', async ({ page, fx }) => {
  illustrate(fx.library, 'shared', 'dans');
  illustrate(fx.sams, 'shared', 'sams');
  await signInThroughTheUi(page, fx, 'dan');
  await expect.poll(() => images(page)).toEqual(['dans', 'shared']);
  await page.context().clearCookies();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
  await page.getByLabel('Username').fill('sam');
  await page.getByLabel('Password').fill('correct horse battery');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect.poll(() => images(page)).toEqual(['dans', 'sams', 'shared']);
  await page.goto(`${fx.url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: 'Sign out' }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await expect.poll(() => images(page)).toEqual(['dans', 'shared']);
});
