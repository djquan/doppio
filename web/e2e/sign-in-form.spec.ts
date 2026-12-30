import { expect, PASSWORD, signInThroughTheUi, setupThroughTheUi, submitSignIn, test } from './support/test.ts';

test('the password hint names the length the server asks for', async ({ page, doppio }) => {
  await page.goto(doppio.url);
  await expect(page.getByText('10 to 256 characters.')).toBeVisible();
  await expect(page.getByLabel('Password')).toHaveAttribute('minlength', '10');
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/account`);
  await expect(page.getByLabel('New password')).toHaveAttribute('minlength', '10');
});

test('setup and password changes count emoji once and check both limits before sending', async ({ page, doppio }) => {
  const requests: string[] = [];
  page.on('request', (request) => {
    const path = new URL(request.url()).pathname;
    if (path === '/api/v1/setup' || path === '/api/v1/me/password') requests.push(path);
  });
  await page.goto(doppio.url);
  await page.getByLabel('Setup token').fill(doppio.setupToken);
  await page.getByLabel('Username').fill('river');
  await page.getByLabel('Password').fill('🌊'.repeat(9));
  await page.getByRole('button', { name: 'Create the first account' }).click();
  await expect(page.getByRole('alert')).toHaveText('Use 10 to 256 characters for the new password.');
  expect(requests).toEqual([]);
  await page.getByLabel('Password').fill('🌊'.repeat(10));
  await page.getByRole('button', { name: 'Create the first account' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(doppio.url + '/#/settings/account');
  const current = page.getByLabel('Current password');
  const next = page.getByLabel('New password');
  await current.fill('🌊'.repeat(10));
  await next.fill('a'.repeat(257));
  await page.getByRole('button', { name: 'Change password' }).click();
  await expect(page.getByRole('alert')).toHaveText('Use 10 to 256 characters for the new password.');
  expect(requests).toEqual(['/api/v1/setup']);
  await next.fill('🌊'.repeat(256));
  await page.getByRole('button', { name: 'Change password' }).click();
  await expect(page.getByText('Password changed.')).toBeVisible();
  await expect(current).toHaveValue('');
  await expect(next).toHaveValue('');
  expect(requests).toEqual(['/api/v1/setup', '/api/v1/me/password']);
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
  await submitSignIn(page, doppio, 'dan', PASSWORD);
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

test('an ended session does not stand in the way of reading offline', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.context().clearCookies();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const form = page.getByRole('heading', { name: 'Your session ended' });
  await expect(form).toBeVisible();
  await page.context().setOffline(true);
  await page.evaluate(() => dispatchEvent(new Event('focus')));
  await expect(form).toHaveCount(0);
  await page.context().setOffline(false);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(form).toBeVisible();
});

test('signing in elsewhere closes the form even while a change cannot be stored', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.route('**/api/v1/documents/*', (route) => (route.request().method() === 'PATCH' ? route.fulfill({ status: 500, json: { error: { code: 'internal', message: 'boom' } } }) : route.continue()));
  await page.getByRole('listitem').filter({ has: page.getByRole('button', { name: 'Archive' }) }).first().getByRole('button', { name: 'Archive' }).click();
  const session = await page.context().cookies();
  await page.context().clearCookies();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const form = page.getByRole('heading', { name: 'Your session ended' });
  await expect(form).toBeVisible();
  await page.context().addCookies(session);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(form).toHaveCount(0);
});
