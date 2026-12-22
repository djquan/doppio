import type { Page } from '@playwright/test';
import { expect, installApp, replicaNames, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const TOLD = 'Signed out on this device. The server could not be reached, so Doppio will tell it as soon as it answers.';

async function signOut(page: Page, url: string) {
  await page.goto(`${url}/#/settings/account`);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.getByRole('button', { name: 'Sign out' }).last().click();
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
}
const hasSession = async (page: Page) => (await page.context().cookies()).some((c) => c.name === 'doppio_session' && c.value !== '');

test('signing out while the server is stopped lasts, and the server hears of it when it is back', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await installApp(page);
  await fx.down();
  await signOut(page, fx.url);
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
  await signOut(page, fx.url);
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
  await signOut(page, fx.url);
  await expect.poll(() => hasSession(page)).toBe(false);
  expect(await replicaNames(page)).toEqual([]);
});

test('signing in again replaces a sign out that was still waiting', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  fx.mode = 'proxy';
  await signOut(page, fx.url);
  fx.mode = 'ok';
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});
