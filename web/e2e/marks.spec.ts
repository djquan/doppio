import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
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

test('undoing a highlight deletion offline keeps the last note and review when it syncs', async ({ page, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const doc = uuidv7();
  const id = uuidv7();
  const html = '<article><p>🌳 Walk across the <em>old</em> bridge at sunset.</p></article>';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/bridge', html, at: 1 });
  const original = await api.put(`/highlights/${id}`, {
    document_id: doc, quote: 'across the old bridge', color: 'blue', tags: ['walk'], note: 'Sunset', at: 2,
  });
  await api.patch(`/highlights/${id}`, { at: 3, reviewed_at: 3, review_interval_days: 7 });
  await signInThroughTheUi(page, doppio, 'dan');
  await page.goto(`${doppio.url}/#/read/${doc}`);
  const pieces = page.locator('.body mark[data-ink="blue"]');
  await expect(pieces).toHaveCount(3);
  await page.context().setOffline(true);
  await pieces.first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await editor.locator('textarea').fill('Moonrise 🌙');
  await editor.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(pieces).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo', exact: true }).click({ timeout: 4000 });
  await expect(pieces).toHaveText(['across the ', 'old', ' bridge']);
  const replacement = await pieces.first().getAttribute('data-hid');
  expect(replacement).not.toBe(id);
  await page.context().setOffline(false);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(async () => (await api.get('/highlights')).highlights).toEqual([
    { ...original, id: replacement, note: 'Moonrise 🌙', reviewed_at: 3, review_interval_days: 7 },
  ]);
});

test('a color change from another device keeps keyboard focus and the selected words', async ({ page, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const doc = uuidv7();
  const id = uuidv7();
  const html = '<article><p>Walk across the <em>old</em> bridge at sunset.</p></article>';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/bridge', html, at: 1 });
  await api.put(`/highlights/${id}`, { document_id: doc, quote: 'across the old bridge', color: 'yellow', at: 2 });
  await signInThroughTheUi(page, doppio, 'dan');
  await page.goto(`${doppio.url}/#/read/${doc}`);
  const pieces = page.locator(`.body mark[data-hid="${id}"]`);
  await expect(pieces).toHaveText(['across the ', 'old', ' bridge']);
  await pieces.first().focus();
  await api.patch(`/highlights/${id}`, { color: 'blue', at: 3 });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.locator('.body mark[data-ink="blue"]')).toHaveCount(3);
  await expect(pieces.first()).toBeFocused();

  await pieces.evaluateAll(([first, , last]) =>
    getSelection()!.setBaseAndExtent(first!.firstChild!, 0, last!.firstChild!, 7),
  );
  const selected = () => page.evaluate(() => getSelection()!.toString());
  expect(await selected()).toBe('across the old bridge');
  await api.patch(`/highlights/${id}`, { color: 'green', at: 4 });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.locator('.body mark[data-ink="green"]')).toHaveCount(3);
  expect(await selected()).toBe('across the old bridge');
  await expect(page.getByRole('toolbar', { name: 'Highlight the selection' })).toBeVisible();
});

test('the first remote mark and the last note can come and go under a selection', async ({ page, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const doc = uuidv7();
  const id = uuidv7();
  const html = '<article><p>🌳 Walk across the <em>old</em> bridge at sunset.</p></article>';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/bridge', html, at: 1 });
  await page.setViewportSize({ width: 2560, height: 1440 });
  await signInThroughTheUi(page, doppio, 'dan');
  await page.goto(`${doppio.url}/#/read/${doc}`);
  const paragraph = page.locator('.body p');
  await paragraph.evaluate((p) => getSelection()!.setBaseAndExtent(p.lastChild!, 7, p.firstChild!, 3));
  const toolbar = page.getByRole('toolbar', { name: 'Highlight the selection' });
  const selected = () => page.evaluate(() => getSelection()!.toString());
  const words = 'Walk across the old bridge';
  await expect(toolbar).toBeVisible();
  expect(await selected()).toBe(words);

  const path = `/highlights/${id}`;
  const note = page.getByRole('button', { name: /Check the crossing/ });
  await api.put(path, { document_id: doc, quote: 'the old bridge', note: 'Check the crossing', at: 2 });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(paragraph.locator('mark')).toHaveText(['the ', 'old', ' bridge']);
  await expect(note).toBeVisible();
  expect(await selected()).toBe(words);

  await api.del(path);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(paragraph.locator('mark')).toHaveCount(0);
  await expect(note).toHaveCount(0);
  expect(await selected()).toBe(words);
  await expect(toolbar).toBeVisible();
});

test('a new overlapping highlight keeps the focused highlight and a backwards selection', async ({ page, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const doc = uuidv7();
  const first = uuidv7();
  const other = uuidv7();
  const html = '<article><p>🌳 Walk across the <em>old</em> bridge at sunset.</p></article>';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/bridge', html, at: 1 });
  await api.put(`/highlights/${first}`, { document_id: doc, quote: 'across the old bridge', at: 2 });
  await signInThroughTheUi(page, doppio, 'dan');
  await page.goto(`${doppio.url}/#/read/${doc}`);
  const pieces = page.locator(`.body mark[data-hid="${first}"]`);
  await expect(pieces).toHaveText(['across the ', 'old', ' bridge']);
  await pieces.first().focus();
  await pieces.evaluateAll(([start, , end]) =>
    getSelection()!.setBaseAndExtent(end!.firstChild!, 7, start!.firstChild!, 6),
  );
  const selection = () => page.evaluate(() => {
    const s = getSelection()!;
    const r = s.getRangeAt(0);
    return { text: s.toString(), backwards: r.endContainer === s.anchorNode && r.endOffset === s.anchorOffset };
  });
  const original = { text: ' the old bridge', backwards: true };
  expect(await selection()).toEqual(original);

  await api.put(`/highlights/${other}`, { document_id: doc, quote: 'the old bridge at sunset', at: 3 });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const added = page.locator(`.body mark[data-hid="${other}"]`);
  await expect(added.first()).toBeVisible();
  await expect(pieces.first()).toBeFocused();
  expect(await selection()).toEqual(original);
  await api.del(`/highlights/${other}`);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(added).toHaveCount(0);
  await expect(pieces.first()).toBeFocused();
  expect(await selection()).toEqual(original);
  await expect(page.getByRole('toolbar', { name: 'Highlight the selection' })).toBeVisible();
});
