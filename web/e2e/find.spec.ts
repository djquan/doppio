import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import type { RunningServer } from './support/server.ts';
import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

async function open(page: Page, server: RunningServer) {
  const user = await setupAdmin(server.url, server.setupToken);
  const api = authed(server.url, user);
  const doc = uuidv7();
  const mark = uuidv7();
  const middle = '<p>We walked under the open sky until the water disappeared behind the trees.</p>'.repeat(80);
  const html = `<article><h1>On the trail</h1><p>🌊 A <em>River</em> crossing in spring.</p>${middle}<p>At the river crossing in winter.</p></article>`;
  await api.put('/documents/' + doc, { at: 1, html, url: 'https://example.org/trail' });
  await api.put('/highlights/' + mark, { at: 2, document_id: doc, quote: 'crossing in spring', note: 'Go back' });
  await signInThroughTheUi(page, server, user.username);
  await page.goto(server.url + '/#/read/' + doc);
  await expect(page.locator('.body mark').first()).toBeVisible();
  return { api, doc, mark };
}

const active = (page: Page) => page.evaluate(() => {
  const range = CSS.highlights.get('doppio-find')?.values().next().value;
  if (!(range instanceof Range)) return null;
  const { top, bottom } = range.getBoundingClientRect();
  return { text: range.toString(), visible: top > document.querySelector('.top')!.getBoundingClientRect().bottom && bottom < innerHeight - 60 };
});

test('find works offline across formatting and saved marks without changing the article or a note', async ({ page, doppio, context }) => {
  const { mark } = await open(page, doppio);
  await installApp(page);
  await context.setOffline(true);
  await page.reload();
  const body = page.locator('.body');
  await expect(body.locator('mark')).toBeVisible();
  const before = await body.textContent();
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Find in article' }).click();
  const field = page.getByRole('textbox', { name: 'Find in article' });
  await expect(field).toBeFocused();
  await field.fill('river crossing');
  await expect(page.locator('.find [role=status]')).toHaveText('1 of 2');
  await expect.poll(() => active(page)).toEqual({ text: 'River crossing', visible: true });
  await page.getByRole('button', { name: 'Previous match' }).click();
  await expect.poll(() => active(page)).toEqual({ text: 'river crossing', visible: true });
  await page.getByRole('button', { name: 'Next match' }).click();
  await expect.poll(() => active(page)).toEqual({ text: 'River crossing', visible: true });
  await field.fill('[nothing]');
  await expect(page.locator('.find [role=status]')).toHaveText('No matches');
  await expect(page.getByRole('button', { name: 'Next match' })).toBeDisabled();
  expect(await active(page)).toBeNull();
  await page.getByRole('button', { name: 'Close find' }).click();
  expect(await body.textContent()).toBe(before);
  await body.locator(`mark[data-hid="${mark}"]`).click();
  await expect(page.getByRole('textbox', { name: 'Note' })).toHaveValue('Go back');
});

test('stepping through matches with the keyboard does not count as finishing the article', async ({ page, doppio }) => {
  const { api, doc } = await open(page, doppio);
  await page.keyboard.press('f');
  const field = page.getByRole('textbox', { name: 'Find in article' });
  await field.fill('river crossing');
  await field.press('Shift+Enter');
  await expect(page.locator('.find [role=status]')).toHaveText('2 of 2');
  await field.press('Enter');
  await expect(page.locator('.find [role=status]')).toHaveText('1 of 2');
  await field.press('Enter');
  await expect.poll(() => active(page)).toEqual({ text: 'river crossing', visible: true });
  const size = page.viewportSize()!;
  await page.setViewportSize({ ...size, height: size.height + 110 });
  await expect.poll(() => page.evaluate(() => innerHeight)).toBe(size.height + 110);
  await field.press('Escape');
  await expect(page.locator('.reader').getByRole('button', { name: 'More actions' })).toBeFocused();
  expect(await active(page)).toBeNull();
  await page.keyboard.press('u');
  await expect(page.locator('.reader')).toHaveCount(0);
  await expect.poll(async () => (await api.get('/documents/' + doc)).seen).toBe(true);
  await page.locator('.row a.open').first().click();
  await page.locator('.body mark').waitFor();
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight / 2));
  await expect.poll(async () => (await api.get('/documents/' + doc)).progress).toBeGreaterThan(0.3);
  expect((await api.get('/documents/' + doc)).progress).toBeLessThan(0.8);
});

test('a new highlight on another device keeps the active match on the same words', async ({ page, doppio }) => {
  const { api, doc } = await open(page, doppio);
  await page.keyboard.press('f');
  const field = page.getByRole('textbox', { name: 'Find in article' });
  await field.fill('river crossing');
  await field.press('Enter');
  await expect.poll(() => active(page)).toEqual({ text: 'river crossing', visible: true });
  const id = uuidv7();
  await api.put('/highlights/' + id, { document_id: doc, quote: 'crossing in winter', at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.locator(`.body mark[data-hid="${id}"]`)).toBeVisible();
  await expect.poll(() => active(page)).toEqual({ text: 'river crossing', visible: true });
  await expect(field).toBeFocused();
  await field.press('Escape');
  await expect(page.locator(`.body mark[data-hid="${id}"]`)).toHaveText('crossing in winter');
});
