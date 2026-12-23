import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { changeDocument, type Library } from './support/library.ts';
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

test.describe('an image that is still on its way when the person signs out is not kept', () => {
  /** Holds every image back. Returns how to let them through. */
  function hold(fx: Fixture): () => Promise<void> {
    const { promise, resolve } = Promise.withResolvers<void>();
    fx.imagesHeld = promise;
    return async () => {
      resolve();
      // Long enough for the page and the worker to store what they were waiting for.
      await new Promise((ok) => setTimeout(ok, 1000));
    };
  }
  const pictureAskedBy = (page: Page) => page.waitForRequest(/images\/sig\/pic$/);
  async function signOut(page: Page, fx: Fixture) {
    await page.goto(`${fx.url}/#/settings/account`);
    await page.getByRole('button', { name: 'Sign out' }).click();
    await page.getByRole('button', { name: 'Sign out' }).last().click();
    // The server hears of it last, after the library and its images were removed here.
    await expect.poll(async () => (await page.context().cookies()).filter((c) => c.name === 'doppio_session')).toEqual([]);
  }

  test('while the app gets ready for being offline', async ({ page, fx }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
    await installApp(page);
    illustrate(fx.library, 'pic');
    const { ids, contents } = fx.library;
    contents.get(ids.first)!.content_id = 2;
    changeDocument(fx.library, ids.first, { content_id: 2 });
    const letThrough = hold(fx);
    const asked = pictureAskedBy(page);
    await syncNow(page);
    await asked;
    await signOut(page, fx);
    await letThrough();
    expect(await images(page)).toEqual([]);
  });

  test('in another tab', async ({ page, context, fx }) => {
    illustrate(fx.library, 'pic');
    const letThrough = hold(fx);
    const asked = pictureAskedBy(page);
    await signInThroughTheUi(page, fx, 'dan');
    await asked;
    const other = await context.newPage();
    await signOut(other, fx);
    await letThrough();
    expect(await images(other)).toEqual([]);
  });

  test.describe('from an article that was just opened', () => {
    test.use({ serviceWorkers: 'block' });

    test('and is not kept offline by itself', async ({ page, fx }) => {
      const archived = [...fx.library.sim.documents.values()].find((d) => d.value.location === 'archive')!.value;
      fx.library.contents.set(archived.id, { content_id: 1, html: '<p>Text.</p><p><img src="/api/v1/images/sig/pic" alt="pic"></p>' });
      await signInThroughTheUi(page, fx, 'dan');
      await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
      const letThrough = hold(fx);
      const asked = pictureAskedBy(page);
      await page.goto(`${fx.url}/#/read/${archived.id}`);
      await asked;
      await signOut(page, fx);
      await letThrough();
      expect(await images(page)).toEqual([]);
    });
  });
});
