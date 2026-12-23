import type { Page } from '@playwright/test';
import { VERSION } from '../src/replica/db.ts';
import { expect, replicaNames, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';

// Without a worker, every part of the app comes from the server.
test.use({ serviceWorkers: 'block' });

test.beforeEach(async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});

const openAt = (page: Page, name: string, version: number) =>
  page.evaluate(
    ([name, version]) =>
      new Promise<string>((ok) => {
        const req = indexedDB.open(name as string, version as number);
        req.onsuccess = () => (req.result.close(), ok('opened'));
        req.onblocked = () => ok('blocked');
        req.onerror = () => ok(req.error!.name);
      }),
    [name, version] as const,
  );

test('a library that a newer version opened says so instead of opening forever', async ({ page, fx }) => {
  const [name] = await replicaNames(page);
  await page.goto(`${fx.url}/icon.svg`);
  expect(await openAt(page, name!, VERSION + 1)).toBe('opened');
  await page.goto(`${fx.url}/#/inbox`);
  await expect(page.getByRole('heading', { name: 'This page is older than your library' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Try again' })).toBeVisible();
});

test('a tab lets a later version upgrade the library and says it has to be reloaded', async ({ page, fx, context }) => {
  const [name] = await replicaNames(page);
  const later = await context.newPage();
  await later.goto(`${fx.url}/icon.svg`);
  expect(await openAt(later, name!, VERSION + 1)).toBe('opened');
  await expect(page.getByRole('heading', { name: 'Doppio was updated in another tab' })).toBeVisible();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});

test('a library that another tab holds says so, then opens by itself', async ({ page, fx, context }) => {
  const [name] = await replicaNames(page);
  const other = await context.newPage();
  await other.goto(`${fx.url}/icon.svg`);
  await page.goto(`${fx.url}/icon.svg`);
  await other.evaluate((name) => new Promise<void>((ok) => {
    const req = indexedDB.open(name!);
    req.onsuccess = () => {
      addEventListener('let-go', () => req.result.close());
      indexedDB.deleteDatabase(name!).onblocked = () => ok();
    };
  }), name);
  await page.goto(`${fx.url}/#/inbox`);
  await expect(page.getByRole('heading', { name: 'Opening your library takes long' })).toBeVisible({ timeout: 12_000 });
  await other.evaluate(() => dispatchEvent(new Event('let-go')));
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Opening your library takes long' })).toHaveCount(0);
});

test('an old tab reloads itself once when a screen is gone, and does not loop', async ({ page, fx }) => {
  fx.gone = /Reader-.*\.js/;
  const before = fx.loads;
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => fx.loads).toBe(before + 1);
  await expect(page.getByRole('heading', { name: 'This screen did not load' })).toBeVisible();
  await page.waitForTimeout(700);
  expect(fx.loads).toBe(before + 1);
  fx.gone = null;
  await page.getByRole('button', { name: 'Reload' }).click();
  await expect(page.getByRole('heading', { name: FIRST })).toBeVisible();
});

test('an old tab keeps what is being typed when a screen is gone', async ({ page, fx }) => {
  fx.gone = /Reader-.*\.js/;
  const before = fx.loads;
  await page.getByRole('button', { name: 'Save a link' }).click();
  await page.getByPlaceholder('https://').fill('https://example.org/half-typed');
  await page.evaluate((id) => (location.hash = `#/read/${id}`), fx.library.ids.first);
  await expect(page.getByRole('heading', { name: 'This screen did not load' })).toBeAttached();
  await page.waitForTimeout(700);
  expect(fx.loads).toBe(before);
  await expect(page.getByPlaceholder('https://')).toHaveValue('https://example.org/half-typed');
});
