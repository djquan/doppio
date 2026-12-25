import { invite, setupAdmin, PASSWORD } from './support/api.ts';
import { expect, replicaNames, setupThroughTheUi, signInThroughTheUi, submitSignIn, test } from './support/test.ts';

test('the first person sets the app up and stays signed in after a reload', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(page.getByText('Nothing in your inbox')).toBeVisible();
});

test('a wrong password says so and the right one gets in', async ({ page, doppio }) => {
  await setupAdmin(doppio.url, doppio.setupToken);
  await submitSignIn(page, doppio, 'dan', 'not the password');
  await expect(page.getByRole('alert')).toHaveText('That username and password do not match.');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
});

test('signing out returns to the sign in screen and deletes the local copy', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  expect(await replicaNames(page)).toHaveLength(1);
  await page.goto(`${doppio.url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: 'Sign out' }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  expect(await replicaNames(page)).toEqual([]);
});

test('an admin invites someone who joins with the link and sees their own library', async ({ page, browser, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/account`);
  await page.getByRole('button', { name: 'Create an invite' }).click();
  const link = await page.locator('code').first().innerText();
  expect(link).toContain('/#/join/');

  const guest = await browser.newContext();
  const g = await guest.newPage();
  await g.goto(link);
  await expect(g.getByRole('heading', { name: 'Join your household' })).toBeVisible();
  await expect(g.getByLabel('Invite code')).not.toHaveValue('');
  await g.getByLabel('Username').fill('sam');
  await g.getByLabel('Password').fill(PASSWORD);
  await g.getByRole('button', { name: 'Create account' }).click();
  await expect(g.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await g.goto(`${doppio.url}/#/settings/account`);
  await expect(g.getByText('sam')).toBeVisible();
  await expect(g.getByRole('heading', { name: 'Invite someone' })).toHaveCount(0);
  await guest.close();
});

test('two people in one browser never see each other and sign out removes the replica', async ({ page, doppio }) => {
  const admin = await setupAdmin(doppio.url, doppio.setupToken);
  await invite(doppio.url, admin, 'sam');

  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  const first = await replicaNames(page);
  expect(first).toEqual([`doppio-${admin.id}`]);

  await page.goto(`${doppio.url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: 'Sign out' }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();

  await page.getByLabel('Username').fill('sam');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  const second = await replicaNames(page);
  expect(second).toHaveLength(1);
  expect(second).not.toEqual(first);
  await page.goto(`${doppio.url}/#/settings/account`);
  await expect(page.getByText('sam')).toBeVisible();
});
