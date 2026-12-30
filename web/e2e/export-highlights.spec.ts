import { readFile } from 'node:fs/promises';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

test('the reader exports just the open article in reading order with offline notes', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const url = 'https://example.test/walk?access=private';
  const quotes = ['We followed the river.', 'A crane stood on the far bank.'];
  for (const [index, title] of ['River walk', 'Personal journal'].entries()) {
    const id = uuidv7();
    await api.put(`/documents/${id}`, {
      title, at: Date.now(), url: index ? 'https://example.test/diary' : url,
      html: `<article>${quotes.map((q) => `<p>${q}</p>`).join('')}</article>`,
    });
    for (const quote of [...quotes].reverse()) {
      await api.put(`/highlights/${uuidv7()}`, {
        document_id: id, quote, note: index ? 'Keep this private' : '', tags: ['river'], at: Date.now(),
      });
    }
  }
  await signInThroughTheUi(page, doppio, user.username);
  await page.getByRole('link', { name: /River walk/ }).first().click();
  const marks = page.locator('.body mark[data-hid]');
  await expect(marks).toHaveCount(2);
  await context.setOffline(true);
  await marks.first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await editor.getByLabel('Note').fill('Remember the map');
  await editor.getByRole('button', { name: 'Done' }).click();
  const more = page.locator('.reader').getByRole('button', { name: 'More actions' });
  const dialog = page.getByRole('dialog', { name: 'Export highlights' });
  for (const format of ['Markdown', 'JSON']) {
    await more.click();
    await page.getByRole('button', { name: 'Export highlights' }).click({ timeout: 4000 });
    await expect(dialog).toContainText('River walk');
    await expect(dialog).toContainText('2 highlights');
    await expect(dialog.getByLabel('Include original links')).not.toBeChecked();
    if (format === 'Markdown') await dialog.getByLabel('Include original links').check();
    const saving = page.waitForEvent('download');
    await dialog.getByRole('button', { name: format }).click();
    const text = await readFile(await (await saving).path(), 'utf8');
    expect(text).toContain('Remember the map');
    expect(text).not.toContain('Keep this private');
    if (format === 'JSON') {
      expect(text).not.toContain('example.test');
      expect(JSON.parse(text)).toEqual([expect.objectContaining({
        title: 'River walk', highlights: quotes.map((quote) => expect.objectContaining({ quote, tags: ['river'] })),
      })]);
    } else expect(text).toContain(url);
    await expect(dialog).toHaveCount(0);
  }
});

test('offline export and scrolling preserve titles beyond the first page of articles', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  for (let i = 0; i < 65; i++) {
    const doc = uuidv7();
    const quote = `The boat leaves from pier number ${i}.`;
    await api.put(`/documents/${doc}`, {
      at: i + 1, url: `https://example.org/pier/${i}`, title: `Pier ${i}`, html: `<article><p>${quote}</p></article>`,
    });
    await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote, tags: i === 0 ? ['first'] : [], at: i + 1 });
  }
  await signInThroughTheUi(page, doppio, user.username);
  await page.goto(`${doppio.url}/#/highlights`);
  await expect(page.locator('.head')).toContainText('65 highlights');
  await context.setOffline(true);
  const titles = page.locator('section.doc h2 a');
  await expect(titles).toHaveCount(60);
  await page.getByRole('button', { name: 'Export highlights' }).click();
  const saving = page.waitForEvent('download');
  await page.getByRole('button', { name: 'JSON' }).click();
  const exported: { title: string }[] = JSON.parse(await readFile(await (await saving).path(), 'utf8'));
  const expected = Array.from({ length: 65 }, (_, i) => `Pier ${64 - i}`);
  expect(exported.map((g) => g.title)).toEqual(expected);
  await titles.last().scrollIntoViewIfNeeded();
  await expect(titles).toHaveText(expected);
  await page.locator('.filters').getByRole('link', { name: 'first' }).click();
  await expect(titles).toHaveText(['Pier 0']);
  await expect(page.locator('.wrap .quote')).toHaveText('The boat leaves from pier number 0.');
});

test('offline exports include every matching highlight even below the last rendered row', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  const url = 'https://example.org/shore?edition=7';
  const quotes = Array.from({ length: 90 }, (_, i) => `A walk along the shore number ${i}.`);
  await api.put(`/documents/${doc}`, {
    at: 1, url, html: `<article>${quotes.map((q) => `<p>${q}</p>`).join('')}</article>`,
  });
  for (const quote of quotes) {
    await api.put(`/highlights/${uuidv7()}`, {
      document_id: doc, quote, note: quote === quotes[0] ? 'Other note' : 'On the water',
      tags: quote === quotes[0] ? [] : ['sea'], at: 2,
    });
  }
  await signInThroughTheUi(page, doppio, user.username);
  await page.goto(`${doppio.url}/#/highlights`);
  await expect(page.locator('.head')).toContainText('90 highlights');
  await context.setOffline(true);
  await page.locator('.filters').getByRole('link', { name: 'sea' }).click();
  const open = page.getByRole('button', { name: 'Export highlights' });
  const dialog = page.getByRole('dialog', { name: 'Export highlights' });
  const links = dialog.getByLabel('Include original links');
  const save = async (name: string, suffix: string) => {
    const done = page.waitForEvent('download');
    await dialog.getByRole('button', { name }).click();
    const file = await done;
    expect(file.suggestedFilename()).toBe('doppio-highlights.' + suffix);
    await expect(dialog).toHaveCount(0);
    return readFile(await file.path(), 'utf8');
  };
  await expect(page.locator('.wrap .quote')).toHaveCount(60);
  await open.click();
  await expect(dialog).toContainText('89 highlights');
  await expect(dialog).toContainText('Tagged sea');
  await expect(links).not.toBeChecked();
  const md = await save('Markdown', 'md');
  expect(md).not.toContain('example.org');
  expect(md).not.toContain('Other note');
  expect(md.split('\n').filter((line) => line.startsWith('> '))).toEqual(quotes.slice(1).map((q) => '> ' + q));
  await page.locator('.filters').getByRole('link', { name: 'All' }).click();
  await open.click();
  await links.check();
  const json = JSON.parse(await save('JSON', 'json'));
  expect(json).toHaveLength(1);
  expect(json[0].url).toBe(url);
  expect(json[0].highlights).toHaveLength(90);
  expect(json[0].highlights[0].note).toBe('Other note');
  expect(json[0].highlights.at(-1).quote).toBe(quotes.at(-1));
  await open.click();
  await expect(links).not.toBeChecked();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
});
