import type { Page } from '@playwright/test';
import { changeDocument } from './support/library.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const titles = (page: Page) => page.locator('main li .title');
const toast = (page: Page, text: string) => page.locator('.toast').filter({ hasText: text });
async function save(page: Page, url: string, button = 'Save to inbox') {
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(url);
  await page.getByRole('button', { name: button }).click();
}

test('a link saved from the inbox is on top at once, while what arrives by itself still waits', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  const before = await titles(page).allTextContents();
  const other = [...fx.library.sim.documents.values()].find((d) => d.value.location === 'archive')!.value;
  changeDocument(fx.library, other.id, { location: 'inbox', sort_at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('button', { name: '1 new item. Show' })).toBeVisible();

  await fx.down();
  await save(page, 'https://example.org/mine');
  await expect(titles(page)).toHaveText(['https://example.org/mine', ...before]);
  await expect(page.getByRole('button', { name: '1 new item. Show' })).toBeVisible();
  await expect(toast(page, 'Saved to your inbox.')).toBeVisible();
  await expect(toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' })).toHaveCount(0);
  await fx.up();
});

test('a link saved from further down the list offers the way up', async ({ page, fx }) => {
  await page.setViewportSize({ width: 390, height: 300 });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  await page.evaluate(() => scrollTo(0, 1000));
  const scrolled = await page.evaluate(() => scrollY);
  expect(scrolled).toBeGreaterThan(40);
  await fx.down();
  await save(page, 'https://example.org/mine');
  await expect(titles(page)).toHaveCount(4);
  await toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' }).click();
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
  await expect(titles(page).first()).toBeInViewport();
  await fx.up();
});

test('a list that is only a little down also offers the way up', async ({ page, fx }) => {
  await page.setViewportSize({ width: 390, height: 300 });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  await page.evaluate(() => scrollTo(0, 20));
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(20);
  await save(page, 'https://example.org/mine');
  await expect(titles(page)).toHaveCount(4);
  await toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' }).click();
  await expect(titles(page).first()).toBeInViewport();
  await expect(titles(page).first()).toContainText('mine');
});

test('the way to a saved link leads out of an article that was opened since', async ({ page, fx }) => {
  await page.setViewportSize({ width: 390, height: 300 });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  await page.evaluate(() => scrollTo(0, 1000));
  await save(page, 'https://example.org/mine');
  await expect(titles(page)).toHaveCount(4);
  // By key, because the message lies over the last row of so short a screen.
  await page.locator('main li a').last().press('Enter');
  await expect(page.locator('.reader h1')).toBeVisible();
  await toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' }).click();
  await expect(page).toHaveURL(/#\/inbox$/);
  await expect(titles(page).first()).toContainText('mine');
});

test('the way to a saved link also works in a list that was come back to', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  await page.goto(`${fx.url}/#/settings/feeds`);
  await expect(page.getByRole('heading', { name: 'Follow a feed' })).toBeVisible();
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData('text/plain', 'https://example.org/mine');
    document.body.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true }));
  });
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(toast(page, 'Saved to your inbox.')).toBeVisible();
  await page.goBack();
  await expect(titles(page)).toHaveCount(3);
  await toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' }).click();
  await expect(titles(page).first()).toContainText('mine');
  await expect(page.getByRole('button', { name: /new item/ })).toHaveCount(0);
});

test('a link saved beside an open article leaves that open', async ({ page, fx, isMobile }) => {
  test.skip(isMobile, 'one screen at a time');
  await page.setViewportSize({ width: 1440, height: 900 });
  await signInThroughTheUi(page, fx, 'dan');
  await titles(page).nth(1).click();
  await expect(page.locator('.reader h1')).toBeVisible();
  const url = page.url();
  await save(page, 'https://example.org/mine');
  await expect(titles(page).first()).toContainText('mine');
  await expect(toast(page, 'Saved to your inbox.')).toBeVisible();
  await expect(toast(page, 'Saved to your inbox.').getByRole('button', { name: 'Show' })).toHaveCount(0);
  expect(page.url()).toBe(url);
});

test('a link saved for another list offers the way there', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  await save(page, 'https://example.org/mine', 'Save for later');
  await expect(titles(page)).toHaveCount(3);
  await toast(page, 'Saved for later.').getByRole('button', { name: 'Show' }).click();
  await expect(page.getByRole('heading', { name: 'Later' })).toBeVisible();
  await expect(titles(page).first()).toBeVisible();
  await expect(page).toHaveURL(/#\/later$/);
});

test('saving a page that is in the list brings it up, once', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(titles(page)).toHaveCount(3);
  const [first, second, third] = await titles(page).allTextContents();
  const known = [...fx.library.sim.documents.values()].find((d) => d.value.title === third!.trim())!.value;
  await save(page, known.url!);
  await expect(titles(page)).toHaveText([third!, first!, second!]);
});
