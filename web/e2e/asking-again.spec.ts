import type { Page } from '@playwright/test';
import { changeDocument } from './support/library.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

/** What the page asked the server for with this ending, so far. */
function asked(page: Page, ending: string) {
  const seen = { times: 0 };
  page.on('request', (r) => void (new URL(r.url()).pathname.endsWith(ending) && seen.times++));
  return seen;
}
/** The connection comes back, and the app reads what is new from start to end. */
async function sync(page: Page) {
  const read = page.waitForResponse((r) => r.url().includes('/api/v1/sync'));
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await read;
  await page.waitForTimeout(500);
}

test('the settings ask for the mailbox once when they open, and once after each sync', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await sync(page);
  const mailbox = asked(page, '/mailbox');
  await page.goto(`${fx.url}/#/settings/newsletters`);
  await expect(page.getByRole('heading', { name: 'Newsletters' }).first()).toBeVisible();
  await page.waitForTimeout(500);
  expect(mailbox.times).toBe(1);
  for (let i = 0; i < 3; i++) await sync(page);
  expect(mailbox.times).toBe(4);
});

test('pages that the server does not have are asked for again only after a sync', async ({ page, fx }) => {
  changeDocument(fx.library, fx.library.ids.margins, { kind: 'pdf' });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await expect(page.locator('.body mark').first()).toBeVisible();
  await sync(page);
  const pages = asked(page, '/pages');
  const missing = page.getByTestId('body-notice').filter({ hasText: 'The server has no pages for this PDF.' });
  for (let i = 0; i < 2; i++) {
    await page.keyboard.press('o');
    await expect(missing).toBeVisible();
    await page.keyboard.press('o');
    await expect(page.locator('.body')).toBeVisible();
  }
  await page.keyboard.press('o');
  await page.waitForTimeout(300);
  expect(pages.times).toBe(1);
  for (let i = 0; i < 3; i++) await sync(page);
  expect(pages.times).toBe(4);
});
