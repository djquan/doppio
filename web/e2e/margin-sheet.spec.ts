import { expect, signInThroughTheUi, test } from './support/test.ts';

test('the sheet of highlights is closed until it is pulled up', async ({ page, fx }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: 'The case for slow software that works offline' }).click();
  const grip = page.getByRole('button', { name: /highlights$/ });
  const sheet = page.getByRole('dialog', { name: 'Highlights' });
  await expect(grip).toBeVisible();
  await expect(sheet).toHaveCount(0);
  await grip.click();
  await expect(sheet.getByRole('button', { name: 'Edit highlight' }).first()).toBeVisible();
  await sheet.getByRole('button', { name: 'Close' }).click();
  await expect(sheet).toHaveCount(0);
  await expect(grip).toBeFocused();
});
