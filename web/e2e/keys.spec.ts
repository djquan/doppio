import type { Page } from '@playwright/test';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const row = (page: Page) => page.getByRole('listitem').filter({ hasText: FIRST });
const hash = (page: Page) => new URL(page.url()).hash;

for (const key of ['Enter', 'Space']) {
  test(`${key} presses the button that has focus`, async ({ page, fx }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(row(page)).toBeVisible();
    await row(page).getByRole('button', { name: 'Archive' }).focus();
    await page.keyboard.press(key);
    await expect.poll(() => fx.library.sim.documents.get(fx.library.ids.first)!.value.location).toBe('archive');
    expect(hash(page)).toBe('#/inbox');

    await page.getByRole('status').filter({ hasText: 'Archived.' }).getByRole('button', { name: 'Undo' }).focus();
    await page.keyboard.press(key);
    await expect.poll(() => fx.library.sim.documents.get(fx.library.ids.first)!.value.location).toBe('inbox');

    await page.goto(`${fx.url}/#/settings/account`);
    await page.getByRole('button', { name: 'Sign out' }).focus();
    await page.keyboard.press(key);
    await expect(page.getByRole('button', { name: 'Stay signed in' })).toBeVisible();
  });
}

test('Enter follows the link that has focus', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.locator('nav').getByRole('link', { name: 'Highlights' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Highlights' })).toBeVisible();
});

test('J then Enter opens the next article, also after a place in the menu was clicked', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.locator('nav').getByRole('link', { name: 'Later' }).click();
  await page.locator('nav').getByRole('link', { name: /^Inbox/ }).click();
  await expect(row(page)).toBeVisible();
  await page.keyboard.press('j');
  await expect(row(page).getByRole('link', { name: FIRST })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: FIRST })).toBeVisible();
});

test('the down arrow in an article moves focus to the paragraph, so a screen reader reads it', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await row(page).getByRole('link', { name: FIRST }).click();
  await expect(page.locator('.body p').first()).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('[data-focused-block]')).toBeFocused();
});

test('a highlight is read out in full', async ({ page, fx }) => {
  const h = [...fx.library.sim.highlights.values()].find((r) => r.value.quote.length > 60)!.value;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.document_id}`);
  const marks = page.locator(`mark[data-hid="${h.id}"]`);
  await expect(marks.first()).toBeVisible();
  await expect(marks.first()).toHaveAccessibleName((await marks.first().textContent())!.replace(/\s+/g, ' ').trim());
  await expect(marks.first()).toHaveAccessibleDescription('Highlight. Press Enter to edit.');
});
