import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { authed, setupAdmin } from './support/api.ts';
import { paper, saveFiles } from './support/files.ts';
import { Doppio } from './support/restartable.ts';
import { root } from './support/server.ts';
import { expect, installApp, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

test('a recovery file stays local until confirmed and one invalid passage rejects the entire file', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await page.goto(doppio.url + '/#/settings/account');
  await context.setOffline(true);
  const choose = async (rows: unknown) => {
    const open = page.getByRole('button', { name: 'Import recovered highlights' });
    await expect(open).toBeVisible();
    const picker = page.waitForEvent('filechooser');
    await open.click();
    await (await picker).setFiles({ name: 'passages.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(rows)) });
  };
  const copy = { title: 'Rain & fog', quote: 'Clouds over ☕', note: 'On the train', color: 'pink', tags: ['notes'] };
  const download = page.getByRole('button', { name: 'Download recovered highlights' });
  const add = page.getByRole('button', { name: 'Keep on this device' });
  await choose([copy, { ...copy, document_id: 'untrusted' }]);
  await expect(page.getByRole('alert').filter({ hasText: 'Check highlight 2' })).toContainText('Nothing was imported.');
  await expect(download).toHaveCount(0);
  await expect(add).toHaveCount(0);

  await choose([{ ...copy, quote: '', note: 'A note without its passage' }]);
  await expect(page.getByText('A note without its passage')).toBeVisible();
  await page.getByRole('button', { name: 'Cancel import' }).click();
  await choose([copy]);
  await expect(page.getByText('Rain & fog', { exact: true })).toBeVisible();
  await expect(download).toHaveCount(0);
  await page.getByRole('button', { name: 'Cancel import' }).click();
  await expect(add).toHaveCount(0);
  await expect(download).toHaveCount(0);
  await choose([copy, copy]);
  await add.click();
  await expect(page.getByText('Added 1 local copy.')).toBeVisible();
  await choose([copy]);
  await add.click();
  await expect(page.getByText('These copies are already on this device.')).toBeVisible();
  await page.reload();
  const saved = page.waitForEvent('download');
  await download.click();
  expect(JSON.parse(await readFile(await (await saved).path(), 'utf8'))).toEqual([copy]);
  await context.setOffline(false);
  expect((await (await page.request.get(doppio.url + '/api/v1/highlights')).json()).highlights).toEqual([]);
});

test('clearing recovered highlights leaves new copies from another tab intact', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  const other = await context.newPage();
  const account = doppio.url + '/#/settings/account';
  await page.goto(account);
  await other.goto(account);
  await expect(other.getByRole('button', { name: 'Import recovered highlights' })).toBeVisible();
  await context.setOffline(true);
  const copy = (quote: string) => ({ title: 'The trail', quote, note: 'A note', color: 'green', tags: [] });
  const importCopy = async (tab: typeof page, quote: string) => {
    await tab.getByLabel('Recovery file').setInputFiles({
      name: 'passages.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify([copy(quote)])),
    });
    await tab.getByRole('button', { name: 'Keep on this device' }).click();
    await expect(tab.getByText('Added 1 local copy.')).toBeVisible();
  };
  await importCopy(page, 'First');
  await page.getByRole('button', { name: 'Clear recovered highlights' }).click();
  await importCopy(other, 'Second');
  await expect(page.getByText(/You have 2 local copies/)).toBeVisible();
  await expect(page.getByText(/Delete this local copy/)).toBeVisible();
  await page.getByRole('button', { name: 'Delete local copies' }).click();
  await expect(page.getByText('Local copy cleared.')).toBeVisible();
  await page.reload();
  await expect(page.getByText(/You have 1 local copy/)).toBeVisible();
  const file = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download recovered highlights' }).click();
  expect(JSON.parse(await readFile(await (await file).path(), 'utf8'))).toEqual([copy('Second')]);
});

test('pending deletions in a Chrome download never become recovered passages', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await page.goto(doppio.url + '/#/settings/account');
  await context.setOffline(true);
  const pending = (rows: unknown[]) => page.getByLabel('Recovery file').setInputFiles({
    name: 'pending-highlights.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(rows)),
  });
  const removed = { quote: 'Previously deleted', remove: true };
  const saved = { quote: 'A new line', note: 'On the train', color: 'green' };
  await pending([removed]);
  await expect(page.getByText('This file contains only deletions. Nothing was imported.')).toBeVisible();
  const keep = page.getByRole('button', { name: 'Keep on this device' });
  await expect(keep).toHaveCount(0);
  await pending([removed, saved]);
  await expect(page.getByText(/Pending deletions are skipped/)).toBeVisible();
  await expect(page.getByText(removed.quote)).toHaveCount(0);
  await expect(page.getByText(saved.quote)).toBeVisible();
  await keep.click();
  await expect(page.getByText('Added 1 local copy.')).toBeVisible();
  const file = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download recovered highlights' }).click();
  expect(JSON.parse(await readFile(await (await file).path(), 'utf8'))).toEqual([{ ...saved, title: '', tags: [] }]);
});

test('an offline reader can narrow a large recovery file by title, passage, note and tag', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await saveFiles(page, paper());
  await page.getByRole('link', { name: 'Reading Pages in Order' }).first().click();
  await expect(page.locator('.prose p', { hasText: 'A page is made for the eye.' }).first()).toBeVisible();
  await page.goto(doppio.url + '/#/settings/account');
  await context.setOffline(true);
  const rows = Array.from({ length: 1_200 }, (_, i) => ({
    title: 'Book ' + i, quote: 'Other passage ' + i, note: 'Travel', color: 'blue', tags: ['route'],
  }));
  rows.push({ title: 'Stones', quote: 'A page is made for the eye.', note: 'At the station', color: 'green', tags: ['ferry'] });
  await page.getByLabel('Recovery file').setInputFiles({
    name: 'recovered.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(rows)),
  });
  await page.getByRole('button', { name: 'Keep on this device' }).click();
  await expect(page.getByText('Added 1201 local copies.')).toBeVisible();
  await page.goto(doppio.url + '/#/inbox');
  await page.getByRole('link', { name: 'Reading Pages in Order' }).first().click();
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Recovered highlights', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Recovered highlights' });
  const filter = dialog.getByLabel('Filter recovered highlights');
  const passages = dialog.getByRole('button', { name: 'Restore to this article' });
  await expect(passages).toHaveCount(10);
  await expect(filter).toBeVisible();
  await dialog.getByRole('button', { name: 'Show more highlights' }).click();
  await expect(passages).toHaveCount(20);
  await filter.fill('missing');
  await expect(dialog.getByText('No matching highlights.')).toBeVisible();
  await filter.fill('stones EYE station ferry');
  await expect(passages).toHaveCount(1);
  await expect(dialog.getByText('At the station')).toBeVisible();
  await passages.click();
  await expect(dialog.getByText('Already in this article')).toBeVisible();
  await filter.clear();
  await expect(passages).toHaveCount(10);
  await dialog.getByRole('button', { name: 'Close' }).click();
  await expect(page.locator('.prose mark')).toHaveText('A page is made for the eye.');
});

test('a restored server missing an uploaded PDF leaves the offline quote and note available for recovery', async ({ page }) => {
  const server = await new Doppio(join(root, 'web/dist')).open();
  try {
    const owner = await setupAdmin(server.url, server.setupToken);
    const api = authed(server.url, owner);
    await signInThroughTheUi(page, server, owner.username);
    await installApp(page);
    await server.backUp();
    await saveFiles(page, paper());
    const title = 'Reading Pages in Order';
    await page.getByRole('link', { name: title }).first().click();
    const quote = 'A page is made for the eye.';
    const paragraph = page.locator('.prose p', { hasText: quote }).first();
    await expect(paragraph).toBeVisible();
    server.connect('refuse');
    await paragraph.evaluate((p, words) => {
      const node = p.firstChild!;
      const start = node.textContent!.indexOf(words);
      getSelection()!.setBaseAndExtent(node, start, node, start + words.length);
    }, quote);
    await page.getByRole('toolbar', { name: 'Highlight the selection' }).getByRole('button', { name: /green/i }).click();
    const mark = paragraph.locator('mark');
    await expect(mark).toHaveText(quote);
    await mark.click();
    const dialog = page.getByRole('dialog', { name: 'Edit highlight' });
    await dialog.getByLabel('Note').fill('On the train');
    await dialog.getByRole('button', { name: 'Done' }).click();
    await expect(dialog).toHaveCount(0);
    await page.goto('about:blank');
    await server.restore();
    server.connect('open');
    expect((await api.get('/documents')).documents).toEqual([]);
    await page.goto(server.url + '/#/settings/account');
    const recover = page.getByRole('button', { name: 'Download recovered highlights' });
    await expect(recover).toBeVisible({ timeout: 15000 });
    await page.getByRole('button', { name: 'Sign out', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Discard and sign out' })).toBeVisible();
    await page.getByRole('button', { name: 'Stay signed in' }).click();
    await page.context().setOffline(true);
    await page.reload();
    const file = page.waitForEvent('download');
    await recover.click();
    const path = await (await file).path();
    expect(JSON.parse(await readFile(path, 'utf8'))).toEqual([
      { title, quote, note: 'On the train', color: 'green', tags: [] },
    ]);
    await expect(recover).toBeVisible();
    expect((await api.get('/highlights')).highlights).toEqual([]);
    await page.getByRole('button', { name: 'Clear recovered highlights' }).click();
    await page.getByRole('button', { name: 'Delete local copies' }).click();
    await expect(page.getByText('Local copy cleared.')).toBeVisible();
    await expect(recover).toHaveCount(0);
    await page.getByLabel('Recovery file').setInputFiles(path);
    await page.getByRole('button', { name: 'Keep on this device' }).click();
    await expect(recover).toBeVisible();
    await page.context().setOffline(false);
    await page.goto(server.url + '/#/inbox');
    await saveFiles(page, paper());
    await page.getByRole('link', { name: title }).first().click();
    await expect(paragraph).toBeVisible();
    await page.context().setOffline(true);
    const openCopies = async () => {
      await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
      await page.getByRole('button', { name: 'Recovered highlights', exact: true }).click({ timeout: 4000 });
    };
    const copies = page.getByRole('dialog', { name: 'Recovered highlights' });
    await openCopies();
    await expect(copies).toContainText(title);
    await expect(copies).toContainText('On the train');
    await copies.getByRole('button', { name: 'Close' }).click();
    await expect(mark).toHaveCount(0);
    await openCopies();
    await copies.getByRole('button', { name: 'Restore to this article' }).click();
    await expect(copies).toContainText('Already in this article');
    await copies.getByRole('button', { name: 'Close' }).click();
    await page.reload();
    await expect(paragraph).toBeVisible();
    await openCopies();
    await expect(copies).toContainText('Already in this article');
    await expect(copies.getByRole('button', { name: 'Restore to this article' })).toHaveCount(0);
    await copies.getByRole('button', { name: 'Close' }).click();
    await page.context().setOffline(false);
    await expect.poll(async () => (await api.get('/highlights')).highlights).toEqual([
      expect.objectContaining({ quote, note: 'On the train', color: 'green', anchor: expect.objectContaining({ start: expect.any(Number) }) }),
    ]);
    await expect(mark).toHaveText(quote);
    await page.goto(server.url + '/#/settings/account');
    await expect(recover).toBeVisible();
    await page.getByRole('button', { name: 'Clear recovered highlights' }).click();
    await page.getByRole('button', { name: 'Keep highlights' }).click();
    await expect(recover).toBeVisible();
    await page.getByRole('button', { name: 'Clear recovered highlights' }).click();
    await page.getByRole('button', { name: 'Delete local copies' }).click();
    await expect(page.getByText('Local copy cleared.')).toBeVisible();
    await expect(recover).toHaveCount(0);
    await page.reload();
    await expect(page.getByText(/Import recovered highlights or pending changes/)).toBeVisible();
    await expect(recover).toHaveCount(0);
    expect((await api.get('/highlights')).highlights).toHaveLength(1);
  } finally {
    await server.close();
  }
});
