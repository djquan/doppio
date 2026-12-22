import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { expect, installApp, PASSWORD, signInThroughTheUi, test } from './support/test.ts';

/** The address the system opens for a share: the installed manifest's action and parameter names. */
async function shareUrl(fx: Fixture, shared: { title?: string; text?: string; url?: string }) {
  const { share_target: target } = await (await fetch(`${fx.url}/manifest.webmanifest`)).json();
  expect(target.method).toBe('GET');
  const url = new URL(target.action, fx.url);
  for (const [field, value] of Object.entries(shared)) url.searchParams.set(target.params[field], value);
  return url.href;
}

const dialog = (page: Page) => page.getByRole('dialog', { name: 'Save a link' });
const address = (page: Page) => dialog(page).getByLabel('Web address');

test('a shared link opens a filled in save, and nothing is saved until the person says so', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  // Android puts the address in `text`, after whatever the other app adds.
  await page.goto(await shareUrl(fx, { title: 'A shared page', text: 'Look at this: https://example.org/wiki/Ink_(pen).' }));
  await expect(address(page)).toHaveValue('https://example.org/wiki/Ink_(pen)');
  await expect(dialog(page)).toContainText('A shared page');
  expect(fx.library.sim.requests.filter((r) => r.startsWith('PUT'))).toEqual([]);

  await dialog(page).getByRole('button', { name: 'Save to inbox' }).click();
  await expect.poll(() => [...fx.library.sim.documents.values()].map((r) => r.value)).toContainEqual(
    expect.objectContaining({ url: 'https://example.org/wiki/Ink_(pen)', title: 'A shared page' }),
  );
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(dialog(page)).toHaveCount(0);
});

test('a link shared while signed out waits through a reload and the sign in', async ({ page, fx }) => {
  await page.goto(await shareUrl(fx, { text: 'https://example.org/before-sign-in' }));
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await page.reload();
  await page.getByLabel('Username').fill('dan');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(address(page)).toHaveValue('https://example.org/before-sign-in');
});

test('a link shared while offline is kept and sent later', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  await fx.down();
  await page.goto(await shareUrlOffline(fx, page, 'https://example.org/on-a-train'));
  await expect(address(page)).toHaveValue('https://example.org/on-a-train');
  await dialog(page).getByRole('button', { name: 'Save for later' }).click();
  await expect(page.getByText('Saved for later.')).toBeVisible();
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => [...fx.library.sim.documents.values()].map((r) => r.value)).toContainEqual(
    expect.objectContaining({ url: 'https://example.org/on-a-train', location: 'later' }),
  );
});

/** The server is down, so the system uses the manifest it installed. The page's cache has the same one. */
async function shareUrlOffline(fx: Fixture, page: Page, text: string) {
  const target = await page.evaluate(async () => (await (await fetch('/manifest.webmanifest')).json()).share_target);
  const url = new URL(target.action, fx.url);
  url.searchParams.set(target.params.text, text);
  return url.href;
}

test('sharing text without an address asks for one', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(await shareUrl(fx, { text: 'just a thought' }));
  await expect(dialog(page).getByRole('alert')).toHaveText('There was no web address in what you shared.');
});
