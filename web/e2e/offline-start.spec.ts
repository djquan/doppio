import { bodiesStored, expect, installApp, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';

test.beforeEach(async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await installApp(page);
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});

test('the library opens at once while the server accepts connections and never answers', async ({ page, fx }) => {
  fx.mode = 'hang';
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible({ timeout: 3000 });
});

test('an article opens from the offline copy after the server stops', async ({ page, fx }) => {
  await expect.poll(() => bodiesStored(page)).toBeGreaterThan(4);
  await fx.down();
  await page.reload();
  await page.getByRole('link', { name: FIRST }).click();
  await expect(page.getByText('A reader that only works online is a website with a nicer font.').first()).toBeVisible();
  await fx.up();
});

test('a session that ended shows the library with the sign in form over it', async ({ page, context }) => {
  await context.clearCookies();
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
});

test('the reader follows a page saved offline to the copy that was already there', async ({ page, fx }) => {
  await fx.down();
  await page.getByRole('button', { name: 'Save a link' }).click();
  await page.getByPlaceholder('https://').fill('https://notes.example.com/marginalia');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('button', { name: /new item/ }).click();
  await page.getByRole('link', { name: 'https://notes.example.com/marginalia' }).click();
  await expect(page.getByTestId('body-notice')).toContainText('This page has not been fetched yet.');
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('heading', { name: /^Marginalia, or why/ })).toBeVisible();
  await expect(page.locator('.body')).toContainText('It is fuller.');
  expect(page.url()).toContain(fx.library.ids.margins);
});
