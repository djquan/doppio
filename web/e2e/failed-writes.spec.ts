import type { Page } from '@playwright/test';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const row = (page: Page) => page.getByRole('listitem').filter({ hasText: FIRST });
const failure = (page: Page) => page.getByText(/There is no room left on this device/);

/** A browser cannot be made to run out of room on request, so its storage calls throw what a full one throws. */
const fillTheDisk = (page: Page) =>
  page.evaluate(() => {
    for (const k of ['put', 'add'] as const) {
      IDBObjectStore.prototype[k] = () => {
        throw new DOMException('full', 'QuotaExceededError');
      };
    }
  });

test('an archive that could not be stored says so and does not say Archived', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await fillTheDisk(page);
  await row(page).hover();
  await row(page).getByRole('button', { name: 'Archive' }).click();
  await expect(failure(page)).toBeVisible();
  await expect(page.getByText(/^Archived/)).toHaveCount(0);
});

test('archiving from the reader stays on the article when it could not be stored', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await row(page).getByRole('link', { name: FIRST }).click();
  await expect(page.locator('.body p').first()).toBeVisible();
  await fillTheDisk(page);
  await page.getByRole('button', { name: 'Archive', exact: true }).first().click();
  await expect(failure(page)).toBeVisible();
  await expect(page.getByRole('heading', { name: FIRST })).toBeVisible();
});

test('a link that could not be saved stays in the dialog', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await fillTheDisk(page);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Save a link' });
  await dialog.getByLabel('Web address').fill('https://example.org/keep-me');
  await dialog.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(dialog.getByRole('alert')).toContainText('There is no room left on this device');
  await expect(dialog.getByLabel('Web address')).toHaveValue('https://example.org/keep-me');
});

test('a note that could not be stored is kept when the person goes back, and stored at the next start', async ({ page, fx }) => {
  const h = [...fx.library.sim.highlights.values()][0]!;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.value.document_id}`);
  await page.locator(`mark[data-hid="${h.value.id}"]`).first().click();
  await fillTheDisk(page);
  await page.getByRole('dialog', { name: 'Edit highlight' }).getByRole('textbox', { name: 'Note' }).fill('keep this');
  await page.goBack();
  await expect(failure(page)).toBeVisible();
  await page.reload();
  await expect.poll(() => h.value.note).toBe('keep this');
});

test('a note and a tag that could not be stored stay where they were typed', async ({ page, fx }) => {
  const h = [...fx.library.sim.highlights.values()][0]!.value;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.document_id}`);
  await page.locator(`mark[data-hid="${h.id}"]`).first().click();
  await fillTheDisk(page);
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await editor.getByRole('textbox', { name: 'Note' }).fill('keep this');
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(editor.getByRole('alert')).toContainText('There is no room left on this device');
  await expect(editor.getByRole('textbox', { name: 'Note' })).toHaveValue('keep this');
  const tag = editor.getByRole('combobox', { name: 'Add a tag' });
  await tag.fill('slow');
  await tag.press('Enter');
  await expect(editor.getByRole('alert')).toHaveCount(2);
  await expect(tag).toHaveValue('slow');
});

test('a color that could not be stored is not shown as the one the highlight has', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(row(page)).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await page.locator('.body mark[data-ink="yellow"]').first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await expect(editor.getByRole('radio', { name: 'yellow' })).toBeChecked();
  await fillTheDisk(page);
  await editor.getByRole('radio', { name: 'blue' }).click();
  await expect(failure(page)).toBeVisible();
  await expect(editor.getByRole('radio', { name: 'yellow' })).toBeChecked();
});
