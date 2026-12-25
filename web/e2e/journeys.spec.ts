import { startOrigin, type Origin } from './support/origin.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

let origin: Origin;
test.beforeAll(async () => void (origin = await startOrigin()));
test.afterAll(async () => origin.stop());

test('save a page, read it offline, highlight it, and the highlight survives a reload', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(`${origin.url}/post`);
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: /Origin article/ }).click();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
  await installApp(page);

  await context.setOffline(true);
  await page.reload();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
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
  await expect(page.locator('mark[data-hid]')).toHaveText('quick brown fox');
  await page.reload();
  await expect(page.locator('mark[data-hid]')).toHaveText('quick brown fox');
});

test('find a feed from a site address, follow it, and read its item', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/feeds`);
  await page.getByLabel('Site or feed address').fill(origin.url);
  await page.getByRole('button', { name: 'Find feeds' }).click();
  await page.getByRole('button', { name: 'Follow' }).click();
  await page.goto(`${doppio.url}/#/feed`);
  await expect(page.getByText('Origin article')).toBeVisible();
  await expect(page.getByRole('listitem').filter({ hasText: 'Origin article' }).getByText('Origin feed')).toBeVisible();
  await page.getByRole('link', { name: 'Origin article' }).click();
  await page.locator('.byline').getByRole('link', { name: 'Origin feed' }).click();
  await expect(page.getByRole('heading', { name: 'Origin feed' })).toBeVisible();

  const unseen = () => page.evaluate(async () => (await (await fetch('/api/v1/documents?seen=false')).json()).documents.length);
  await expect.poll(unseen).toBe(0);
  await page.getByRole('link', { name: 'Seen', exact: true }).click();
  await page.getByRole('button', { name: 'Mark as unseen' }).click();
  await expect.poll(unseen).toBe(1);
  await page.getByRole('link', { name: 'Unseen', exact: true }).click();
  await page.getByRole('button', { name: 'Mark all as seen' }).click();
  await expect.poll(unseen).toBe(0);
  await page.keyboard.press('z');
  await expect(page.getByRole('link', { name: 'Origin article' })).toBeVisible();
  await expect.poll(unseen).toBe(1);
});

test('nested paragraphs of a saved page have space between them', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(`${origin.url}/nested`);
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: /Nested article/ }).click();
  const [first, second] = [page.locator('.body').getByText('First paragraph'), page.locator('.body').getByText('Second paragraph')];
  await expect(second).toBeVisible();
  expect(await second.evaluate((el) => el.parentElement!.matches('.prose'))).toBe(false);
  const [a, b] = [(await first.boundingBox())!, (await second.boundingBox())!];
  expect(b.y - (a.y + a.height)).toBeGreaterThan(10);
});

test('the installed app opens after the server stops', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await expect(page.getByText('Nothing in your inbox')).toBeVisible();
  await doppio.stop();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(page.getByText('Nothing in your inbox')).toBeVisible();
});

test('an article seeded through the API is read from the offline copy after the server stops', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  await authed(doppio.url, dan).put(`/documents/${uuidv7()}`, { url: `${origin.url}/post`, at: Date.now() });
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.getByRole('link', { name: /Origin article/ })).toBeVisible();
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await doppio.stop();
  await page.reload();
  await page.getByRole('link', { name: /Origin article/ }).click();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
});

test('More on a phone opens the other places, and a tap beside it closes it', async ({ page, fx, isMobile }) => {
  test.skip(!isMobile, 'the tab bar is for phones');
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  const more = page.getByRole('button', { name: 'More', exact: true });
  const menu = page.getByRole('dialog', { name: 'More places' });
  await more.click();
  await expect(menu).toBeVisible();
  await page.mouse.click(100, 100);
  await expect(menu).toHaveCount(0);
  await expect(more).toBeFocused();
  await more.click();
  await menu.getByRole('link', { name: 'Archive' }).click();
  await expect(page.getByRole('heading', { name: 'Archive' })).toBeVisible();
  await expect(menu).toHaveCount(0);
  await expect(more).toHaveAttribute('aria-current', 'page');
});

test('the installed app keeps its license and font notices available offline', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await context.setOffline(true);
  for (const [file, text] of [
    ['LICENSE.txt', 'MIT License'],
    ['Literata-OFL.txt', 'The Literata Project Authors'],
    ['SchibstedGrotesk-OFL.txt', 'The Schibsted-Grotesk Project Authors'],
  ] as const) {
    await page.goto(new URL(`/licenses/${file}`, page.url()).href);
    await expect(page.locator('body')).toContainText(text);
  }
});
