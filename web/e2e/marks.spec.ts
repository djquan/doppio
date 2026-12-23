import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { changeDocument } from './support/library.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

/** Another device renames another article, and this one hears of it. */
async function changeElsewhere(page: Page, fx: Fixture, title: string) {
  const other = [...fx.library.sim.documents.values()].find((d) => d.value.location === 'inbox' && d.value.id !== fx.library.ids.margins)!.value;
  changeDocument(fx.library, other.id, { title });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect
    .poll(() =>
      page.evaluate(async (id) => {
        const { name } = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
        return new Promise<string>((ok) => {
          const open = indexedDB.open(name!);
          open.onsuccess = () => {
            const doc = open.result.transaction('documents').objectStore('documents').get(id);
            doc.onsuccess = () => (open.result.close(), ok(doc.result.title));
          };
        });
      }, other.id),
    )
    .toBe(title);
  // What is on screen follows a moment after what is stored.
  await page.waitForTimeout(300);
}

test('a change to another article leaves the focus and the selection where they are', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  const mark = page.locator('.body mark[data-hid]').first();
  await expect(mark).toBeVisible();
  await page.waitForLoadState('networkidle');

  await mark.focus();
  await changeElsewhere(page, fx, 'Changed on the laptop');
  await expect(mark).toBeFocused();

  const selected = () => page.evaluate(() => getSelection()!.toString());
  await mark.evaluate((el) => getSelection()!.setBaseAndExtent(el.firstChild!, 2, el.closest('p, li, blockquote')!, el.closest('p, li, blockquote')!.childNodes.length));
  const words = await selected();
  expect(words.length).toBeGreaterThan(10);
  await changeElsewhere(page, fx, 'Changed again');
  expect(await selected()).toBe(words);
  await expect(page.getByRole('toolbar', { name: 'Highlight the selection' })).toBeVisible();
});

test('a highlight that another device changes is shown as it is now', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  const { sim } = fx.library;
  const row = [...sim.highlights.values()].find((h) => h.value.document_id === fx.library.ids.margins)!;
  const mark = page.locator(`.body mark[data-hid="${row.value.id}"]`).first();
  await expect(mark).toHaveAttribute('data-ink', row.value.color);
  row.value = { ...row.value, color: row.value.color === 'pink' ? 'blue' : 'pink' };
  row.rev = ++sim.rev;
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(mark).toHaveAttribute('data-ink', row.value.color);
  sim.highlights.delete(row.value.id);
  sim.tombs.push({ rev: ++sim.rev, kind: 'highlight', id: row.value.id });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(mark).toHaveCount(0);
});
