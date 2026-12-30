import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, installApp, recoverOnClose, replicaNames, setupThroughTheUi, signInThroughTheUi, signOutThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const TOLD = 'Signed out on this device. The server could not be reached, so Doppio will tell it as soon as it answers.';

const hasSession = async (page: Page) => (await page.context().cookies()).some((c) => c.name === 'doppio_session' && c.value !== '');

test('signing out while the server is stopped lasts, and the server hears of it when it is back', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await installApp(page);
  await fx.down();
  await signOutThroughTheUi(page, fx.url);
  await expect(page.getByText(TOLD)).toBeVisible();
  expect(await replicaNames(page)).toEqual([]);

  await page.reload();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await fx.up();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await expect.poll(() => hasSession(page)).toBe(false);
  await expect(page.getByRole('link', { name: FIRST })).toHaveCount(0);
  expect(await replicaNames(page)).toEqual([]);
});

test('a proxy that answers for Doppio does not count as signing out', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  fx.mode = 'proxy';
  await signOutThroughTheUi(page, fx.url);
  await expect(page.getByText(TOLD)).toBeVisible();
  fx.mode = 'ok';
  expect(await hasSession(page)).toBe(true);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => hasSession(page)).toBe(false);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
});

test('signing out removes a note that was never saved, after saying so', async ({ page, fx }) => {
  const h = [...fx.library.sim.highlights.values()][0]!.value;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.document_id}`);
  await page.locator(`mark[data-hid="${h.id}"]`).first().click();
  await page.getByRole('dialog', { name: 'Edit highlight' }).getByRole('textbox', { name: 'Note' }).fill('a'.repeat(20_001));
  await page.goBack();
  await expect(page.getByText('The note was not saved.')).toBeVisible();
  await page.goto(`${fx.url}/#/settings/account`);
  await expect(page.getByText('1 change has not been sent yet.')).toBeVisible();
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: 'Discard and sign out' }).click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  expect(await page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('doppio.draft')))).toEqual([]);
});

test('signing out asks again when another tab revises a draft without changing the count', async ({ page, context, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const doc = uuidv7();
  const quote = 'A walk across the old bridge';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/bridge', html: `<article><p>${quote}</p></article>`, at: 1 });
  await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote, at: 2 });
  await signInThroughTheUi(page, doppio, 'dan');
  const other = await context.newPage();
  await other.goto(`${doppio.url}/#/read/${doc}`);
  await other.locator('.body mark').first().click();
  const note = other.getByRole('dialog', { name: 'Edit highlight' }).getByLabel('Note');
  const draft = 'a'.repeat(20_001);
  await note.fill(draft);
  await note.blur();
  await page.goto(`${doppio.url}/#/settings/account`);
  await expect(page.getByText('1 change has not been sent yet.')).toBeVisible();
  await page.getByRole('button', { name: 'Sign out' }).click();
  const discard = page.getByRole('button', { name: 'Discard and sign out' });
  await expect(discard).toBeEnabled();
  await note.fill(draft + ' later');
  await note.blur();
  await other.close();
  await discard.click();
  await expect(page.getByRole('alert').filter({ hasText: 'There are newer changes on this device.' })).toBeVisible();
  await page.getByRole('button', { name: 'Stay signed in' }).click();
  await page.goto(`${doppio.url}/#/read/${doc}`);
  await page.locator('.body mark').first().click();
  await expect(page.getByRole('dialog', { name: 'Edit highlight' }).getByLabel('Note')).toHaveValue(draft + ' later');
});

test('signing out preserves a passage saved while another tab closes its library', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/account`);
  const signOut = page.getByRole('button', { name: 'Sign out', exact: true });
  await signOut.click();
  await expect(page.getByRole('button', { name: 'Stay signed in' })).toBeVisible();
  const other = await context.newPage();
  await recoverOnClose(other, doppio.url);
  await signOut.click();
  await expect(other).toHaveTitle('Passage stored');
  await expect(page.getByText('You have 1 local copy on this device.', { exact: false })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('button', { name: 'Download recovered highlights' })).toBeVisible();
  await signOutThroughTheUi(page, doppio.url);
  expect(await replicaNames(page)).toEqual([]);
});

test('signing out works when the storage of the browser is full', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await page.evaluate(() => {
    for (let size = 1 << 20, i = 0; size >= 1; ) {
      try {
        localStorage.setItem(`x${i}`, 'x'.repeat(size));
        i += 1;
      } catch {
        size >>= 1;
      }
    }
  });
  await signOutThroughTheUi(page, fx.url);
  await expect.poll(() => hasSession(page)).toBe(false);
  expect(await replicaNames(page)).toEqual([]);
});

test('signing in again replaces a sign out that was still waiting', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  fx.mode = 'proxy';
  await signOutThroughTheUi(page, fx.url);
  fx.mode = 'ok';
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});
