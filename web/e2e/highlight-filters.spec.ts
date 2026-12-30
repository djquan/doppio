import { readFile } from 'node:fs/promises';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi, test } from './support/test.ts';

test('offline highlight filters survive a passage visit and export only the matching notes', async ({ page, doppio, context }) => {
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  const now = Date.now();
  for (const [i, host] of ['daylight', 'moonrise'].entries()) {
    const id = uuidv7();
    const quotes = ['Café by the lake.', 'Café on the hill.', 'Café in town.', 'Café near home.', 'Far from home.'];
    await api.put('/documents/' + id, {
      at: now, url: 'https://' + host + '.test/walk', title: host + ' journal',
      html: '<article>' + quotes.map((q) => '<p>' + q + '</p>').join('') + '</article>',
    });
    for (const [j, quote] of quotes.entries()) {
      await api.put('/highlights/' + uuidv7(), {
        document_id: id, quote, color: j === 1 ? 'green' : 'blue', tags: [j === 2 ? 'other' : 'walks'],
        note: i === 0 && j === 0 ? 'Summer postcard' : 'Summer private note',
        at: j === 3 ? now - 10 * 86_400_000 : now,
      });
    }
  }
  await signInThroughTheUi(page, doppio, account.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(2);
  await context.setOffline(true);
  await page.goto(doppio.url + '/#/highlights?tag=walks');
  const quotes = page.locator('.wrap a.quote');
  await expect(quotes).toHaveCount(8);
  await expect(page.getByRole('button', { name: 'Filter highlights' })).toBeVisible();
  await page.getByRole('button', { name: 'Filter highlights' }).click();
  const dialog = page.getByRole('dialog', { name: 'Filter highlights' });
  await dialog.getByLabel('Words in passage, note or tags').fill('cafe summer');
  await dialog.getByLabel('Publication or author').fill('daylight');
  await dialog.getByLabel('Color').selectOption('blue');
  await dialog.getByLabel('Highlighted').selectOption('week');
  await dialog.getByRole('button', { name: 'Apply filters' }).click();
  await expect(quotes).toHaveText(['Café by the lake.']);
  await page.reload();
  await expect(quotes).toHaveCount(1);
  await quotes.first().click();
  await expect(page.locator('.reader .body mark').filter({ hasText: 'Café by the lake.' })).toBeVisible();
  await page.goBack();
  await expect(quotes).toHaveText(['Café by the lake.']);
  await page.getByRole('button', { name: 'Export highlights' }).click();
  const exportDialog = page.getByRole('dialog', { name: 'Export highlights' });
  await expect(exportDialog).toContainText('Export 1 highlight');
  const saving = page.waitForEvent('download');
  await exportDialog.getByRole('button', { name: 'JSON' }).click();
  const text = await readFile(await (await saving).path(), 'utf8');
  expect(text).toContain('Summer postcard');
  expect(text).not.toContain('private note');
  await page.getByRole('button', { name: 'Related highlights' }).click();
  const related = page.getByRole('dialog', { name: 'Related highlights' });
  const match = related.getByRole('link');
  await expect(match).toHaveCount(1);
  await expect(match).toContainText('moonrise journal');
  await expect(match).toContainText('walks');
  const target = await match.getAttribute('href');
  const highlight = target && new URLSearchParams(target.split('?')[1]).get('h');
  expect(highlight).toBeTruthy();
  const quote = await match.locator('span').innerText();
  await match.click();
  await expect(page).toHaveURL(doppio.url + '/' + target);
  const passage = page.locator(`.reader .body mark[data-hid="${highlight}"]`);
  await expect(passage).toHaveText(quote);
  await expect(passage).toBeInViewport();
  await page.goBack();
  await expect(related).toHaveCount(0);
  await expect(quotes).toHaveText(['Café by the lake.']);
  await page.getByRole('navigation', { name: 'Filter by tag' }).getByRole('link', { name: 'other' }).click();
  await expect(quotes).toHaveText(['Café in town.']);
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(quotes).toHaveCount(2);
  await page.getByRole('navigation', { name: 'Filter by tag' }).getByRole('link', { name: 'All' }).click();
  await expect(quotes).toHaveCount(10);
});
