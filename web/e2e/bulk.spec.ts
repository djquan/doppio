import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

test('a group can be pinned offline and undo leaves the existing pin alone', async ({ page, doppio, context }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  for (const title of ['North', 'South', 'West']) {
    const html = `<article><h1>${title}</h1>${'<p>The ferry sails every hour.</p>'.repeat(12)}</article>`;
    await api.put(`/documents/${uuidv7()}`, { url: `https://example.com/${title}`, title, html, location: 'archive', at: 1 });
  }
  await signInThroughTheUi(page, doppio, dan.username);
  await installApp(page);
  const archive = () => page.goto(`${doppio.url}/#/archive`);
  const settings = () => page.goto(`${doppio.url}/#/settings/reading`);
  const select = page.getByRole('button', { name: 'Select articles' });
  const dialog = page.getByRole('dialog', { name: 'Select articles' });
  const pin = dialog.getByRole('button', { name: 'Pin text offline' });
  const waiting = page.getByText('Waiting for text', { exact: true });
  await archive();
  await expect(page.locator('.list .row')).toHaveCount(3);
  await context.setOffline(true);
  await select.click();
  await dialog.getByRole('checkbox', { name: /North/ }).check();
  await pin.click();
  await expect(page.getByText('Pinned 1 article on this device.')).toBeVisible();
  await select.click();
  await dialog.getByRole('button', { name: 'Select all' }).click();
  await pin.click();
  await expect(page.getByText('Pinned 2 articles on this device.')).toBeVisible();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.getByText('Undone.', { exact: true })).toBeVisible();
  await settings();
  await expect(waiting).toHaveCount(1);
  await expect(page.getByRole('link', { name: 'North', exact: true })).toBeVisible();
  await archive();
  await select.click();
  await dialog.getByRole('button', { name: 'Select all' }).click();
  await pin.click();
  await expect(page.getByText('Pinned 2 articles on this device.')).toBeVisible();
  await settings();
  await expect(waiting).toHaveCount(3);
  await page.reload();
  await expect(waiting).toHaveCount(3);
  await page.goto(`${doppio.url}/#/search`);
  const shelf = page.getByRole('region', { name: 'Pinned offline' });
  await expect(page.getByRole('searchbox')).toBeVisible();
  await expect(shelf).toHaveCount(0);
  await settings();
  await context.setOffline(false);
  await expect(page.getByText('Text saved', { exact: true })).toHaveCount(3);
  await context.setOffline(true);
  await page.goto(`${doppio.url}/#/search`);
  await page.reload();
  await expect(shelf.getByRole('link')).toHaveCount(3, { timeout: 5000 });
  await page.getByRole('radio', { name: 'Highlights', exact: true }).check();
  await expect(shelf).toHaveCount(0);
  await page.getByRole('radio', { name: 'All', exact: true }).check();
  await shelf.getByRole('link', { name: /South/ }).click();
  await expect(page.locator('.body')).toContainText('The ferry sails every hour.');
});

test('a selection archives offline, restores each seen state and adds a tag without losing another device’s tags', async ({ page, doppio, context }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const ids = [uuidv7(), uuidv7(), uuidv7()];
  const paths = ids.map((id) => `/documents/${id}`);
  const titles = ['Fishing boats', 'Lighthouse', 'Town square'];
  for (const [i, path] of paths.entries()) {
    const title = titles[i]!;
    const html = `<article><h1>${title}</h1>${'<p>Seven fishing boats waited for high tide.</p>'.repeat(12)}</article>`;
    await api.put(path, { url: `https://example.org/shore/${i}`, title, html, tags: ['coast'], at: i + 1 });
  }
  await api.patch(paths[1]!, { seen: true, at: Date.now() });
  await signInThroughTheUi(page, doppio, dan.username);
  const select = page.getByRole('button', { name: 'Select articles' });
  const picker = page.getByRole('dialog', { name: 'Select articles' });
  const choose = async () => {
    await select.click();
    await picker.getByRole('checkbox', { name: /Fishing boats/ }).check();
    await picker.getByRole('checkbox', { name: /Lighthouse/ }).check();
    await expect(picker.getByText('2 selected')).toBeVisible();
  };
  await installApp(page);
  await expect(page.locator('.list .row')).toHaveCount(3);
  await context.setOffline(true);
  await choose();
  await picker.getByRole('button', { name: 'Archive' }).click();
  await expect(page.locator('.list .row')).toHaveCount(1);
  await expect(page.locator('.list .row')).toContainText('Town square');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(page.locator('.list .row')).toHaveCount(3);
  await expect(page.locator('.row.unseen')).toHaveCount(2);
  await choose();
  await picker.getByRole('button', { name: 'Add tag' }).click();
  await picker.getByRole('textbox', { name: 'Tag' }).fill('Sea air');
  await picker.getByRole('button', { name: 'Apply tag' }).click();
  await expect(picker).toHaveCount(0);
  await api.patch(paths[0]!, { tags: ['coast', 'other'], at: Date.now() });
  await page.reload();
  await choose();
  await picker.getByRole('button', { name: 'Mark as seen' }).click();
  await expect(page.locator('.row.unseen')).toHaveCount(1);
  await page.reload();
  await expect(page.locator('.row.unseen')).toHaveCount(1);
  await context.setOffline(false);
  const states = async () => Promise.all(paths.map(async path => {
    const { location, seen, tags } = await api.get(path);
    return { location, seen, tags };
  }));
  await expect.poll(states).toEqual([
    { location: 'inbox', seen: true, tags: ['coast', 'other', 'sea-air'] },
    { location: 'inbox', seen: true, tags: ['coast', 'sea-air'] },
    { location: 'inbox', seen: false, tags: ['coast'] },
  ]);
  await choose();
  await picker.getByRole('button', { name: 'Archive' }).click();
  await expect.poll(async () => (await states()).map(s => s.location)).toEqual(['archive', 'archive', 'inbox']);
});

test('a full tag list leaves the entire batch unchanged and the selection open for correction', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const paths = [`/documents/${uuidv7()}`, `/documents/${uuidv7()}`];
  for (const [i, path] of paths.entries()) {
    const title = i ? 'Box of letters' : 'Last train';
    await api.put(path, { url: `https://example.org/letter/${i}`, title, at: i + 1,
      html: `<article><h1>${title}</h1>${'<p>Inside the letter was a ticket.</p>'.repeat(18)}</article>`,
      tags: i ? Array.from({ length: 50 }, (_, j) => 'tag' + j) : [],
    });
  }
  await page.setViewportSize({ width: 320, height: 568 });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.locator('.list .row')).toHaveCount(2);
  const select = page.getByRole('button', { name: 'Select articles' });
  await select.click();
  const picker = page.getByRole('dialog', { name: 'Select articles' });
  await picker.getByRole('button', { name: 'Select all' }).click();
  await picker.getByRole('button', { name: 'Add tag' }).click();
  const field = picker.getByRole('textbox', { name: 'Tag' });
  await expect(field).toBeFocused();
  await field.fill('weekend');
  await field.press('Enter');
  await expect(picker.getByRole('alert')).toContainText('at most 50 tags');
  expect(await picker.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await picker.getByRole('checkbox', { name: /Box of letters/ }).uncheck();
  await picker.getByRole('button', { name: 'Apply tag' }).click();
  await expect(picker).toHaveCount(0);
  await expect.poll(async () => (await api.get(paths[0]!)).tags).toEqual(['weekend']);
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect.poll(async () => (await api.get(paths[0]!)).tags).toEqual([]);
  expect((await api.get(paths[1]!)).tags).toHaveLength(50);
  await select.click();
  await page.keyboard.press('Escape');
  await expect(picker).toHaveCount(0);
  await expect(select).toBeFocused();
});
