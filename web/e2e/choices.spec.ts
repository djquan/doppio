import type { Page } from '@playwright/test';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const theme = (page: Page) => page.getByRole('radiogroup', { name: 'Theme' });

/** Is there something around this choice that is not there without the focus? */
const outlined = (page: Page) =>
  page.evaluate(() => {
    const el = document.activeElement!;
    return [el, el.closest('label')].some((e) => !!e && getComputedStyle(e).outlineStyle !== 'none' && parseFloat(getComputedStyle(e).outlineWidth) >= 2);
  });

test('the arrow keys go through the choices of a setting, and Tab goes to the next setting', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/settings/reading`);
  const choice = (name: string) => theme(page).getByRole('radio', { name });
  await expect(choice('Device')).toBeChecked();
  await choice('Device').focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowDown');
  await expect(choice('Dark')).toBeFocused();
  await expect(choice('Dark')).toBeChecked();
  await expect(choice('Device')).not.toBeChecked();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  expect(await outlined(page)).toBe(true);
  await page.keyboard.press('ArrowLeft');
  await expect(choice('Light')).toBeChecked();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.keyboard.press('Tab');
  await expect(page.getByRole('radiogroup', { name: 'Text size' }).getByRole('radio', { checked: true })).toBeFocused();
});

test('the shortcuts go on working after a choice was made', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/settings/reading`);
  await theme(page).getByRole('radio', { name: 'Dark' }).click();
  await page.keyboard.press('Space');
  await expect(theme(page).getByRole('radio', { name: 'Dark' })).toBeFocused();
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData('text/plain', 'https://example.org/pasted');
    document.activeElement!.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true }));
  });
  await expect(page.getByPlaceholder('https://')).toHaveValue('https://example.org/pasted');
  await page.keyboard.press('Escape');
  await theme(page).getByRole('radio', { name: 'Light' }).click();
  await page.keyboard.press('g');
  await page.keyboard.press('i');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
});

test('in the editor of a highlight the arrow keys change the color, Enter changes nothing and Escape closes it', async ({ page, fx }) => {
  const { sim, ids } = fx.library;
  const { value } = [...sim.highlights.values()].find((h) => h.value.document_id === ids.margins)!;
  const color = () => sim.highlights.get(value.id)!.value.color;
  expect(value.color).toBe('yellow');
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${ids.margins}`);
  const mark = page.locator(`mark[data-hid="${value.id}"]`).first();
  await mark.focus();
  await page.keyboard.press('Enter');
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const ink = (name: string) => editor.getByRole('radio', { name });
  await expect(ink('yellow')).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(ink('green')).toBeFocused();
  await expect(ink('green')).toBeChecked();
  expect(await outlined(page)).toBe(true);
  await expect.poll(color).toBe('green');
  await page.keyboard.press('ArrowRight');
  await expect.poll(color).toBe('blue');
  await page.keyboard.press('Enter');
  await expect(editor).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(editor).toHaveCount(0);
  await expect(mark).toBeFocused();
  await expect(mark).toHaveAttribute('data-ink', 'blue');
  await mark.press('Enter');
  await expect(ink('blue')).toBeFocused();
  await ink('pink').click();
  await expect.poll(color).toBe('pink');
});
