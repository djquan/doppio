import type { Page } from '@playwright/test';
import { expect, signInThroughTheUi, test } from './support/test.ts';

type Reads = Record<string, number>;
declare global {
  interface Window {
    reads: Reads;
  }
}

/** Count what the page reads from its own copy of the library, by store: whole stores, and single rows. */
async function countReads(page: Page) {
  await page.addInitScript(() => {
    window.reads = {};
    for (const how of ['get', 'getAll'] as const) {
      const real = IDBObjectStore.prototype[how] as (...args: unknown[]) => IDBRequest;
      IDBObjectStore.prototype[how] = function (this: IDBObjectStore, ...args: unknown[]) {
        const what = `${how} ${this.name}`;
        window.reads[what] = (window.reads[what] ?? 0) + 1;
        return real.apply(this, args);
      };
    }
  });
}
const reads = (page: Page) => page.evaluate(() => window.reads);
/** Wait until the page has read nothing for a while, and count from there. */
async function countAnew(page: Page) {
  let last = '';
  await expect.poll(async () => last === (last = JSON.stringify(await reads(page))), { intervals: [700] }).toBe(true);
  await page.evaluate(() => (window.reads = {}));
}

test('saving the place in an article does not read highlights, feeds or the text again', async ({ page, fx }) => {
  await countReads(page);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await expect(page.locator('.body mark').first()).toBeVisible();
  await countAnew(page);
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await expect.poll(() => fx.library.sim.documents.get(fx.library.ids.margins)!.value.progress).toBeGreaterThan(0);
  await page.waitForTimeout(700);
  const after = await reads(page);
  expect(after['get documents']).toBeGreaterThan(0);
  expect([after['getAll highlights'], after['getAll subscriptions'], after['get content']]).toEqual([undefined, undefined, undefined]);
});
