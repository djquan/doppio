import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { authed, setupAdmin } from './support/api.ts';
import { paper, saveFiles } from './support/files.ts';
import { Doppio } from './support/restartable.ts';
import { root } from './support/server.ts';
import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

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
    expect(JSON.parse(await readFile(await (await file).path(), 'utf8'))).toEqual([
      { title, quote, note: 'On the train', color: 'green', tags: [] },
    ]);
    await expect(recover).toBeVisible();
    expect((await api.get('/highlights')).highlights).toEqual([]);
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
    await expect(recover).toHaveCount(0);
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Sign out' })).toBeVisible();
    await expect(recover).toHaveCount(0);
    expect((await api.get('/highlights')).highlights).toHaveLength(1);
  } finally {
    await server.close();
  }
});
