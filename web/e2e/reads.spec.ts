import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

declare global {
  interface Window {
    /** Such as `getAll highlights` for a whole store, and `get content <id>` for one row. */
    reads: string[];
  }
}

/** Note what the page reads from its own copy of the library. */
async function noteReads(page: Page) {
  await page.addInitScript(() => {
    window.reads = [];
    for (const how of ['get', 'getAll'] as const) {
      const real = IDBObjectStore.prototype[how] as (...args: unknown[]) => IDBRequest;
      IDBObjectStore.prototype[how] = function (this: IDBObjectStore, ...args: unknown[]) {
        window.reads.push([how, this.name, args[0]].filter(Boolean).join(' '));
        return real.apply(this, args);
      };
    }
  });
}
const reads = (page: Page) => page.evaluate(() => window.reads);
/** Wait until the page has read nothing for a while. */
async function quiet(page: Page) {
  let last = -1;
  await expect.poll(async () => last === (last = (await reads(page)).length), { intervals: [700] }).toBe(true);
}

async function openArticle(page: Page, fx: Fixture) {
  await noteReads(page);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await quiet(page);
  await page.evaluate(() => (window.reads = []));
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await expect(page.locator('.body mark').first()).toBeVisible();
  await quiet(page);
}

test('saving the place in an article does not read highlights, feeds or the text again', async ({ page, fx }) => {
  await openArticle(page, fx);
  await page.evaluate(() => (window.reads = []));
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await expect.poll(() => fx.library.sim.documents.get(fx.library.ids.margins)!.value.progress).toBeGreaterThan(0);
  await quiet(page);
  const after = await reads(page);
  expect(after).toContain(`get documents ${fx.library.ids.margins}`);
  expect(after.filter((r) => /^getAll (highlights|subscriptions)|^get content/.test(r))).toEqual([]);
});

test('the text of an article is not read again when another one is stored', async ({ page, fx }) => {
  await openArticle(page, fx);
  await page.evaluate(() => (window.reads = []));
  const { sim, contents, ids } = fx.library;
  const id = '01900000-0000-7000-8000-00000000beef';
  contents.set(id, { content_id: 1, html: '<p>Just in.</p>' });
  sim.documents.set(id, { value: { ...sim.documents.get(ids.margins)!.value, id, url: 'https://example.org/new', title: 'Just in' }, rev: ++sim.rev, clocks: {} });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => reads(page)).toContain(`get content ${id}`);
  await quiet(page);
  expect(await reads(page)).not.toContain(`get content ${ids.margins}`);
});

test('the tags of all articles and highlights are read once a person adds one, and offered then', async ({ page, fx }) => {
  await openArticle(page, fx);
  const offered = (within: string) => page.locator(`${within} datalist option`).evaluateAll((all) => all.map((o) => (o as HTMLOptionElement).value).sort());
  const tagsOf = (rows: { value: { tags: string[] } }[]) => [...new Set(rows.flatMap((r) => r.value.tags))].sort();
  expect((await reads(page)).filter((r) => r === 'getAll highlights')).toEqual([]);

  const { sim, ids } = fx.library;
  const others = tagsOf([...sim.documents.values()]).filter((t) => !sim.documents.get(ids.margins)!.value.tags.includes(t));
  expect(others.length).toBeGreaterThan(0);
  expect(await offered('.byline')).toEqual([]);
  await page.locator('.byline').getByRole('button', { name: 'Add a tag' }).click();
  await expect.poll(() => offered('.byline')).toEqual(others);
  await page.locator('.byline').getByRole('combobox', { name: 'Add a tag' }).blur();

  const mark = page.locator('.body mark').first();
  const own = sim.highlights.get((await mark.getAttribute('data-hid'))!)!.value.tags;
  await mark.click();
  await expect.poll(() => offered('.editor')).toEqual(tagsOf([...sim.highlights.values()]).filter((t) => !own.includes(t)));
});
