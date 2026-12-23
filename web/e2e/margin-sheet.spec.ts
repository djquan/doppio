import { expect, signInThroughTheUi, test } from './support/test.ts';

test('the sheet of highlights is closed until it is pulled up', async ({ page, fx }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: 'The case for slow software that works offline' }).click();
  const grip = page.getByRole('button', { name: /highlights$/ });
  const edit = page.getByRole('button', { name: 'Edit highlight' }).first();
  await expect(grip).toHaveAttribute('aria-expanded', 'false');
  await expect(edit).toBeHidden();
  await grip.click();
  await expect(edit).toBeVisible();
  await page.getByRole('button', { name: 'Close' }).click();
  await expect(edit).toBeHidden();
  await expect(grip).toBeFocused();
});
