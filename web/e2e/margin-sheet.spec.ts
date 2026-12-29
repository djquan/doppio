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

test('closing highlights returns focus to the new toolbar after a resize', async ({ page, fx, isMobile }) => {
  test.skip(isMobile, 'Touch screens keep the toolbar at the bottom.');
  await page.setViewportSize({ width: 390, height: 844 });
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: 'The case for slow software that works offline' }).click();
  const grip = page.getByRole('button', { name: /highlights$/ });
  await expect(page.locator('html')).toHaveAttribute('data-dock', '');
  await grip.click();
  const sheet = page.getByRole('dialog', { name: 'Highlights' });
  await expect(sheet).toBeVisible();
  await page.setViewportSize({ width: 760, height: 844 });
  await expect(page.locator('.reader button[title="Highlights"]')).toBeVisible();
  await sheet.getByRole('button', { name: 'Close' }).click();
  await expect(grip).toBeFocused();
});
