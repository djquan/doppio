import { expect, PASSWORD, signInThroughTheUi, setupThroughTheUi, test } from './support/test.ts';

test('the password hint names the length the server asks for', async ({ page, doppio }) => {
  await page.goto(doppio.url);
  await expect(page.getByText('At least 10 characters.')).toBeVisible();
  await expect(page.getByLabel('Password')).toHaveAttribute('minlength', '10');
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/account`);
  await expect(page.getByLabel('New password')).toHaveAttribute('minlength', '10');
});

test('after too many wrong passwords the wait is given in minutes that are true', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.context().clearCookies();
  await page.evaluate(async () => {
    for (let i = 0; i < 30; i++) {
      const res = await fetch('/api/v1/session', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"username":"dan","password":"wrong wrong"}' });
      if (res.status === 429) break;
    }
    localStorage.clear();
  });
  await signInThroughTheUi(page, doppio, 'dan', PASSWORD);
  await expect(page.getByRole('alert')).toHaveText('Too many attempts. Wait 15 minutes and try again.');
});

test('the form for an ended session holds the focus', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.context().clearCookies();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
  await expect(page.getByLabel('Username')).toBeFocused();
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press('Tab');
    expect(await page.evaluate(() => document.activeElement !== document.body && !document.activeElement!.closest('form'))).toBe(false);
  }
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(page.getByLabel('Username')).toBeVisible();
});

test('the form for an ended session keeps what was typed while the app tries again', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.context().clearCookies();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const name = page.getByLabel('Username');
  await name.fill('da');
  await page.route('**/api/v1/sync*', async (route) => {
    await new Promise((done) => setTimeout(done, 300));
    await route.continue();
  });
  const again = page.waitForResponse('**/api/v1/sync*');
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await again;
  await expect(name).toHaveValue('da');
  await expect(name).toBeFocused();
});
