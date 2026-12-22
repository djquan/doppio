import { expect, setupThroughTheUi, test } from './support/test.ts';

test('a token is shown once, works as a bearer, and stops working when revoked', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/account`);
  await page.getByLabel('Name', { exact: true }).fill('Extension');
  await page.getByRole('button', { name: 'Create token' }).click();
  const secret = await page.locator('code').first().innerText();
  expect(secret).toMatch(/^dpt_/);
  await page.getByRole('button', { name: 'I have copied it' }).click();
  await expect(page.locator('code')).toHaveCount(0);
  await expect(page.getByText('Never used')).toBeVisible();

  const as = (token: string) => fetch(`${doppio.url}/api/v1/me`, { headers: { authorization: `Bearer ${token}` } });
  expect((await as(secret)).status).toBe(200);

  await page.getByRole('button', { name: 'Revoke Extension' }).click();
  await expect(page.getByText('Revoked Extension.')).toBeVisible();
  expect((await as(secret)).status).toBe(401);
});
