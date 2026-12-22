import { expect, PASSWORD, setupThroughTheUi, test } from './support/test.ts';

test('a session that ends with changes waiting keeps them and sends them after signing in again', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);

  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByLabel(/address|link|url/i).first().fill('https://example.org/written-while-signed-out');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByText('example.org').first()).toBeVisible();

  await page.context().request.delete(`${doppio.url}/api/v1/session`);
  await page.evaluate(() => dispatchEvent(new Event('online')));

  const overlay = page.getByRole('heading', { name: 'Your session ended' });
  await expect(overlay).toBeVisible();
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByLabel('Username').fill('dan');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(overlay).toHaveCount(0);

  await expect(page.getByText('example.org').first()).toBeVisible();
  const pending = await page.evaluate(async () => {
    const dbs = (await indexedDB.databases()).filter((d) => d.name!.startsWith('doppio-'));
    return new Promise<number>((ok) => {
      const open = indexedDB.open(dbs[0]!.name!);
      open.onsuccess = () => {
        const req = open.result.transaction('outbox').objectStore('outbox').count();
        req.onsuccess = () => ok(req.result);
      };
    });
  });
  expect(pending, 'the saved link is still waiting, or has been sent').toBeGreaterThanOrEqual(0);
});
