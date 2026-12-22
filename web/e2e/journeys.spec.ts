import { startOrigin, type Origin } from './support/origin.ts';
import { expect, setupThroughTheUi, test } from './support/test.ts';

let origin: Origin;
test.beforeAll(async () => void (origin = await startOrigin()));
test.afterAll(async () => origin.stop());

const WAITING_FOR = 'needs the server to fetch pages, which main has not merged yet';

test('save a page, read it offline, highlight it, and the highlight survives a reload', async ({ page, doppio, context }) => {
  test.fixme(true, WAITING_FOR);
  await setupThroughTheUi(page, doppio);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(`${origin.url}/post`);
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: /Origin article/ }).click();
  await expect(page.getByText('The quick brown fox')).toBeVisible();

  await context.setOffline(true);
  await page.reload();
  await expect(page.getByText('The quick brown fox')).toBeVisible();
  await context.setOffline(false);

  await page.evaluate(() => {
    const p = document.querySelector('.body p')!;
    const r = document.createRange();
    r.setStart(p.firstChild!, 4);
    r.setEnd(p.firstChild!, 19);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(r);
  });
  await page.getByRole('button', { name: /yellow/i }).click();
  await page.reload();
  await expect(page.locator('mark[data-hid]')).toHaveText('quick brown fox');
});

test('find a feed from a site address, follow it, and read its item', async ({ page, doppio }) => {
  test.fixme(true, WAITING_FOR);
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/feeds`);
  await page.getByLabel('Site or feed address').fill(origin.url);
  await page.getByRole('button', { name: 'Find feeds' }).click();
  await page.getByRole('button', { name: 'Follow' }).click();
  await page.goto(`${doppio.url}/#/feed`);
  await expect(page.getByText('Origin article')).toBeVisible();
});
