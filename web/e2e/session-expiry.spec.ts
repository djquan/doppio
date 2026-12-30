import { expect, outboxCount, PASSWORD, setupThroughTheUi, test } from './support/test.ts';

test('a session that ends with changes waiting keeps them and the list, then signs in again', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);

  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill('https://example.org/written-while-signed-out');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByText('example.org').first()).toBeVisible();

  await page.context().request.delete(`${doppio.url}/api/v1/session`);
  await page.evaluate(() => dispatchEvent(new Event('online')));

  const overlay = page.getByRole('heading', { name: 'Your session ended' });
  await expect(overlay).toBeVisible();
  expect(await outboxCount(page), 'nothing can be sent without a session, and nothing is dropped').toBe(1);

  await page.getByLabel('Username').fill('dan');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(overlay).toHaveCount(0);
  await expect(page.getByText('example.org').first()).toBeVisible();
});
