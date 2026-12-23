import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test } from '@playwright/test';
import { setupAdmin } from '../support/api.ts';
import { addBooks, startCovers } from '../support/books.ts';
import { startExtensionWith } from '../support/extension.ts';
import { NOTEBOOK, startNotebookSite } from '../support/notebook-site.ts';
import { startDoppio, type RunningServer } from '../support/server.ts';
import { signInThroughTheUi } from '../support/test.ts';

/** Books from Kindle at the sizes of a phone, both sides of a Fold 8, and a laptop. */
const out = resolve(import.meta.dirname, '../../screenshots-review/kindle');
mkdirSync(out, { recursive: true });

const SIZES = { phone: [390, 760, true], 'fold8-cover': [440, 640, true], 'fold8-open': [932, 650, true], laptop: [1280, 720, false] } as const;

let doppio: RunningServer;
let covers: Awaited<ReturnType<typeof startCovers>>;
test.beforeAll(async ({ browser }) => {
  doppio = await startDoppio();
  covers = await startCovers(browser);
  await addBooks(doppio.url, await setupAdmin(doppio.url, doppio.setupToken), covers.url);
});
test.afterAll(async () => {
  await covers.stop();
  await doppio.stop();
});

for (const scheme of ['light', 'dark'] as const) {
  for (const [name, [width, height, touch]] of Object.entries(SIZES)) {
    test(`${name} ${scheme}`, async ({ browser }) => {
      const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, hasTouch: touch, isMobile: touch });
      const page = await ctx.newPage();
      const shot = async (screen: string) => {
        await page.evaluate(() => document.fonts.ready);
        await page.waitForTimeout(1500);
        await page.screenshot({ path: `${out}/${screen}-${name}-${scheme}.png` });
      };
      await signInThroughTheUi(page, doppio, 'dan');
      await page.goto(`${doppio.url}/#/highlights`);
      await page.getByRole('heading', { name: /Harbor Clock/ }).waitFor();
      await shot('highlights');
      await page.getByRole('link', { name: /Harbor Clock/ }).click();
      await page.getByRole('list', { name: 'Highlights in this book' }).waitFor();
      await shot('book');
      await page.getByRole('button', { name: /^The bell was rung/ }).click();
      await page.getByRole('dialog').waitFor();
      await shot('editor');
      await ctx.close();
    });
  }
}

for (const scheme of ['light', 'dark'] as const)
  test(`the settings of the extension, ${scheme}`, async () => {
    const doppio = await startDoppio();
    const dan = await setupAdmin(doppio.url, doppio.setupToken);
    const site = await startNotebookSite([
      { asin: 'B0HARBOR01', title: 'The Harbor Clock', author: 'Ingrid Vale', annotated: 'Friday December 4, 2026', rows: [{ offset: 1, quote: 'Agree on it out loud.' }, { offset: 9, without: 'limit' }] },
      { asin: 'B0SMALLG02', title: 'Small Gears', author: 'Tomas Reyn', annotated: 'Monday August 3, 2026', rows: [{ offset: 5, quote: 'Oil is patience.' }] },
    ]);
    const ext = await startExtensionWith(site.args, [doppio.url, 'https://read.amazon.com']);
    const page = ext.context.pages().find((p) => p.url() === ext.options)!;
    await page.setViewportSize({ width: 900, height: 860 });
    await page.emulateMedia({ colorScheme: scheme });
    const shot = (screen: string) => page.screenshot({ path: `${out}/extension-${screen}-${scheme}.png` });
    await page.getByLabel('Address of your Doppio').fill(doppio.url);
    await page.getByLabel('API token').fill(dan.token);
    await page.getByRole('button', { name: 'Connect', exact: true }).click();
    await page.getByRole('button', { name: 'Connect Kindle' }).waitFor();
    await shot('before');
    await page.getByRole('button', { name: 'Connect Kindle' }).click();
    await page.getByText('Amazon wants you to sign in again.').waitFor();
    await shot('sign-in');
    const visit = await ext.context.newPage();
    await visit.goto(NOTEBOOK);
    await visit.getByRole('link', { name: 'Sign in' }).click();
    await page.getByText(/^Reading “/).waitFor({ timeout: 20_000 });
    await shot('reading');
    await expect(page.getByRole('status')).toContainText('Synced today', { timeout: 30_000 });
    await shot('synced');
    await ext.stop();
    await site.stop();
    await doppio.stop();
  });
