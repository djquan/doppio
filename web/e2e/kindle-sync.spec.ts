import type { Page } from '@playwright/test';
import { authed, invite, setupAdmin, type Account } from './support/api.ts';
import { startExtensionWith, type Extension } from './support/extension.ts';
import { startLine, type Line } from './support/line.ts';
import { ACCOUNT, type NoteBook } from './support/notebook-pages.ts';
import { NOTEBOOK, startNotebookSite, type NotebookSite } from './support/notebook-site.ts';
import { expect, test as base } from './support/test.ts';

const books = (): NoteBook[] => [
  {
    asin: 'B0WHALE001',
    title: 'A Whale of a Time',
    author: 'Ada Example',
    annotated: 'Wednesday May 13, 2026',
    rows: [
      { offset: 300, quote: 'the first line', note: 'why this one' },
      { offset: 301, quote: 'the second line', color: 'orange' },
      { offset: 9000, quote: 'the third line', color: 'blue' },
    ],
  },
  {
    asin: 'B0TEAPOT02',
    title: 'Teapots & Kettles',
    author: 'Bo Sample',
    annotated: 'Monday August 3, 2026',
    rows: [{ offset: 10, quote: 'water first' }, { offset: 20, without: 'limit' }, { offset: 30, type: 'NOTE', note: 'a note of its own' }],
  },
];

const test = base.extend<{ site: NotebookSite; ext: Extension; line: Line; dan: Account; settings: Page }>({
  site: async ({}, use) => {
    const site = await startNotebookSite(books());
    await use(site);
    await site.stop();
  },
  line: async ({ doppio }, use) => {
    const line = await startLine(doppio.url);
    await use(line);
    await line.stop();
  },
  ext: async ({ line, site }, use) => {
    const ext = await startExtensionWith(site.args, [line.url, 'https://read.amazon.com']);
    await use(ext);
    await ext.stop();
  },
  dan: async ({ doppio }, use) => use(await setupAdmin(doppio.url, doppio.setupToken)),
  settings: async ({ ext, line, dan }, use) => {
    const page = ext.context.pages().find((p) => p.url() === ext.options)!;
    await toDoppio(page, line.url, dan);
    await use(page);
  },
});
test.skip(({ isMobile }) => isMobile, 'Chrome on a phone has no extensions');
test.setTimeout(120_000);

async function toDoppio(page: Page, url: string, who: Account) {
  await page.getByLabel('Address of your Doppio').fill(url);
  await page.getByLabel('API token').fill(who.token);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByRole('heading', { name: `Connected as ${who.username}` })).toBeVisible();
}

/** The person signs in on Amazon's own page. The extension has no part in it. */
async function signIn(ext: Extension) {
  const page = await ext.context.newPage();
  await page.goto(NOTEBOOK);
  await page.getByRole('link', { name: 'Sign in' }).click();
  await expect(page).toHaveURL(NOTEBOOK);
  return page;
}
const connectKindle = (settings: Page) => settings.getByRole('button', { name: 'Connect Kindle' }).click();
const syncNow = (settings: Page) => settings.getByRole('button', { name: 'Sync now' }).click();
const synced = (settings: Page, words: string | RegExp = 'Synced today') => expect(settings.getByRole('status')).toContainText(words, { timeout: 45_000 });
const own = (site: NotebookSite) => site.asked.filter((r) => r.own);

const highlights = async (url: string, who: Account) =>
  ((await authed(url, who).get('/highlights?limit=200')).highlights as any[]).sort((a, b) => a.document_id.localeCompare(b.document_id) || a.id.localeCompare(b.id));
const quotes = async (url: string, who: Account) => (await highlights(url, who)).map((h) => h.quote || h.note).sort();

const ALL = ['a note of its own', 'the first line', 'the second line', 'the third line', 'water first'];

test('connecting brings every book with its highlights, and says what it found', async ({ site, ext, settings, doppio, dan }) => {
  site.perPage = 2;
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByRole('heading', { name: 'Kindle is connected' })).toBeVisible();
  await expect(settings.getByRole('status')).toContainText('Reading “A Whale of a Time”, 1 of 2 books.', { timeout: 20_000 });
  await expect(settings.getByRole('button', { name: 'Sync now' })).toBeDisabled();
  await synced(settings);
  await expect(settings.getByRole('status')).toContainText('2 books in your notebook, all read this time, 5 new highlights.');
  await expect(settings.getByRole('status')).toContainText('Amazon does not show the text of 1 highlight');

  const { documents } = await authed(doppio.url, dan).get('/documents');
  expect(documents.map((d: any) => [d.kind, d.source, d.title, d.author, d.location]).sort()).toEqual([
    ['book', 'kindle', 'A Whale of a Time', 'Ada Example', 'archive'],
    ['book', 'kindle', 'Teapots & Kettles', 'Bo Sample', 'archive'],
  ]);
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
  const first = (await highlights(doppio.url, dan)).find((h) => h.quote === 'the first line');
  expect(first).toMatchObject({ note: 'why this one', color: 'yellow', position: 3, source: 'kindle', highlighted_at: Date.UTC(2026, 4, 13, 12) });
});

test('it asks Amazon slowly, by name, and only for the notebook', async ({ site, ext, settings }) => {
  const visit = await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  const asked = own(site);
  expect(asked.map(({ url }) => url.searchParams.get('asin'))).toEqual([null, 'B0WHALE001', 'B0TEAPOT02']);
  for (const [i, request] of asked.entries()) {
    expect(request.agent).toMatch(/ Agent\/Doppio$/);
    if (i) expect(request.at - asked[i - 1]!.at).toBeGreaterThanOrEqual(1900);
  }
  await visit.reload();
  expect(site.asked.at(-1)!.agent, 'the visit of the person is not marked').not.toContain('Doppio');
});

test('a second sync asks for the list only, and changes nothing', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  const { cursor } = await authed(doppio.url, dan).get('/sync');
  const before = own(site).length;
  await syncNow(settings);
  await synced(settings, 'none read this time, nothing new');
  expect(own(site).length).toBe(before + 1);

  await settings.getByRole('button', { name: 'Read every book again' }).click();
  await synced(settings, 'all read this time, nothing new');
  expect((await authed(doppio.url, dan).get(`/sync?cursor=${cursor}`)).changes).toEqual([]);
});

test('a refresh brings what is new or changed, and keeps edits, deletions, and what is gone in Kindle', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  const api = authed(doppio.url, dan);
  const stored = await highlights(doppio.url, dan);
  const idOf = (quote: string) => stored.find((h) => h.quote === quote).id;
  await api.patch(`/highlights/${idOf('the first line')}`, { note: 'mine', note_was: 'why this one', tags: ['sea'], color: 'pink', at: Date.now() });
  await api.del(`/highlights/${idOf('the second line')}`);

  const whale = site.books[0]!;
  whale.annotated = 'Thursday December 3, 2026';
  whale.rows = [
    { offset: 300, quote: 'the first line', note: 'why this one' },
    { offset: 301, quote: 'the second line', color: 'orange', note: 'changed in Kindle' },
    { offset: 9500, quote: 'the newest line' },
  ];
  await syncNow(settings);
  await synced(settings, '2 books in your notebook, 1 read this time, 1 new highlight.');

  expect(await quotes(doppio.url, dan)).toEqual(['a note of its own', 'the first line', 'the newest line', 'the third line', 'water first']);
  const first = (await highlights(doppio.url, dan)).find((h) => h.quote === 'the first line');
  expect(first).toMatchObject({ note: 'mine', tags: ['sea'], color: 'pink' });
});

test('a book that was annotated in the last days is read again, because more may have followed that day', async ({ site, ext, settings }) => {
  site.books = site.books.slice(1);
  site.books[0]!.annotated = new Date().toLocaleDateString('en-US', { weekday: 'long', month: 'long', day: 'numeric', year: 'numeric' });
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  site.books[0]!.rows.push({ offset: 40, quote: 'later that day' });
  await syncNow(settings);
  await synced(settings, 'all read this time, 1 new highlight');
});

test('without a sign-in it says so, and goes on by itself once the person has signed in', async ({ site, ext, settings, doppio, dan }) => {
  await connectKindle(settings);
  await expect(settings.getByText('Amazon wants you to sign in.')).toBeVisible({ timeout: 20_000 });
  await expect(settings.getByRole('link', { name: 'Open your notebook' })).toHaveAttribute('href', NOTEBOOK);
  expect(own(site)).toHaveLength(1);
  expect(await quotes(doppio.url, dan)).toEqual([]);

  await signIn(ext);
  await synced(settings);
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
});

test('a session that ends halfway loses nothing, and the next sync goes on where it stopped', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await expect.poll(() => quotes(doppio.url, dan), { timeout: 30_000 }).toHaveLength(3);
  site.signOut();
  await expect(settings.getByText('Amazon wants you to sign in.')).toBeVisible({ timeout: 20_000 });
  expect(await quotes(doppio.url, dan)).toHaveLength(3);
  const before = own(site).length;
  await signIn(ext);
  await synced(settings, '1 read this time');
  expect(own(site).slice(before).map(({ url }) => url.searchParams.get('asin'))).toEqual([null, 'B0TEAPOT02']);
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
});

test('a check for robots ends the sync at once, and is left to the person', async ({ site, ext, settings }) => {
  await signIn(ext);
  site.trouble = 'check';
  await connectKindle(settings);
  await expect(settings.getByText('Amazon wants to know that you are a person.')).toBeVisible({ timeout: 20_000 });
  expect(own(site)).toHaveLength(1);
  site.trouble = null;
  const visit = await ext.context.newPage();
  await visit.goto(NOTEBOOK);
  await synced(settings);
});

test('a page that has changed is not taken for an empty notebook', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  site.trouble = 'changed';
  await syncNow(settings);
  await expect(settings.getByText('The notebook is not as the extension knows it')).toBeVisible({ timeout: 20_000 });
  await expect(settings.getByText('there is no #kp-notebook-library')).toBeVisible();
  await expect(settings.getByText('Last synced today')).toBeVisible();

  site.trouble = null;
  site.books = [];
  await syncNow(settings);
  await expect(settings.getByText('the notebook shows no books')).toBeVisible({ timeout: 20_000 });
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
});

test('one book that cannot be read does not hold up the others, and is tried again', async ({ site, ext, settings, doppio, dan }) => {
  site.oddBooks.add('B0WHALE001');
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  await expect(settings.getByText('Could not read A Whale of a Time.')).toBeVisible();
  expect(await quotes(doppio.url, dan)).toEqual(['a note of its own', 'water first']);
  site.oddBooks.clear();
  await syncNow(settings);
  await synced(settings, '1 read this time, 3 new highlights');
});

test('when nothing at all can be read it says that the page has changed, and does not call it synced', async ({ site, ext, settings }) => {
  site.books = site.books.slice(0, 1);
  site.oddBooks.add('B0WHALE001');
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByText('The notebook is not as the extension knows it')).toBeVisible({ timeout: 20_000 });
  await expect(settings.getByText('Not synced yet.')).toBeVisible();
});

test('books that stay unreadable do not hold up the others', async ({ site, ext, settings, doppio, dan }) => {
  const odd = ['B0ODD00001', 'B0ODD00002', 'B0ODD00003'];
  site.books = [...odd.map((asin) => ({ ...books()[0]!, asin, title: `Odd ${asin.at(-1)}` })), ...site.books];
  for (const asin of odd) site.oddBooks.add(asin);
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByText('The notebook is not as the extension knows it')).toBeVisible({ timeout: 30_000 });
  expect(await quotes(doppio.url, dan)).toEqual([]);
  await syncNow(settings);
  await expect.poll(() => quotes(doppio.url, dan), { timeout: 30_000 }).toEqual(ALL);
  await expect(settings.getByText('Could not read Odd 1, Odd 2, Odd 3.')).toBeVisible({ timeout: 30_000 });
  await expect(settings.getByRole('status')).toContainText('Synced today');
  await expect(settings.getByRole('status')).toContainText('For whoever repairs it: the rows look different.');

  site.oddBooks.delete('B0ODD00003');
  await syncNow(settings);
  await expect(settings.getByText('Could not read Odd 1, Odd 2.')).toBeVisible({ timeout: 30_000 });
});

test('a sync that never came to its end does not stand in the way of the next', async ({ ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByRole('status')).toContainText('Reading “', { timeout: 20_000 });
  await ext.inWorker(async () => {
    const { offscreen, storage } = (globalThis as any).chrome;
    await offscreen.closeDocument();
    const { 'kindle-reading': reading } = await storage.session.get('kindle-reading');
    await storage.session.set({ 'kindle-reading': { ...reading, at: Date.now() - 4 * 60_000 } });
  });
  await expect(settings.getByRole('button', { name: 'Sync now' })).toBeEnabled();
  await syncNow(settings);
  await synced(settings);
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
});

test('a sync that slept with the laptop still says how it went', async ({ site, ext, settings }) => {
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByRole('status')).toContainText('Reading “A Whale', { timeout: 20_000 });
  const nextAt = await ext.inWorker(async () => {
    const { storage } = (globalThis as any).chrome;
    const { 'kindle-reading': reading } = await storage.session.get('kindle-reading');
    await storage.session.set({ 'kindle-reading': { ...reading, at: Date.now() - 10 * 60_000 } });
    return (await storage.local.get('kindle')).kindle.nextAt - Date.now();
  });
  expect(nextAt, 'one that dies is not followed by another at once').toBeGreaterThan(50 * 60_000);
  await synced(settings);
  expect(own(site)).toHaveLength(3);
});

test('a sync that is due runs when the settings are opened', async ({ site, ext, settings }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  const before = own(site).length;
  await ext.inWorker(async () => {
    const { storage } = (globalThis as any).chrome;
    const { kindle } = await storage.local.get('kindle');
    await storage.local.set({ kindle: { ...kindle, nextAt: 0 } });
  });
  await settings.reload();
  await expect.poll(() => own(site).length, { timeout: 20_000 }).toBe(before + 1);
});

test('a notebook without books is said plainly', async ({ site, ext, settings }) => {
  site.books = [];
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings, 'Amazon shows no books with highlights in your notebook.');
});

test('the notebook of someone else at Amazon is left alone until the person says that it is theirs', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  site.books = [{ ...books()[0]!, asin: 'B0OTHER001', title: 'Of someone else' }];
  await syncNow(settings);
  await expect(settings.getByText('None of your books from before are in this notebook.')).toBeVisible({ timeout: 20_000 });
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
  await settings.getByRole('button', { name: 'Read every book again' }).click();
  await synced(settings, '1 book in your notebook, all read this time, 3 new highlights');
});

test('pages that lead in circles are read once', async ({ site, ext, settings, doppio, dan }) => {
  site.perPage = 2;
  site.circles = true;
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings, '5 new highlights');
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
  const pages = (asin: string | null) => own(site).filter(({ url }) => url.searchParams.get('asin') === asin).length;
  expect([pages(null), pages('B0WHALE001'), pages('B0TEAPOT02')]).toEqual([2, 3, 3]);
});

test('when Amazon is busy or gone it stops and says which', async ({ site, ext, settings }) => {
  await signIn(ext);
  site.trouble = 'busy';
  await connectKindle(settings);
  await expect(settings.getByText('Amazon turned the extension away.')).toBeVisible({ timeout: 20_000 });
  expect(own(site)).toHaveLength(1);
  site.trouble = 'down';
  await syncNow(settings);
  await expect(settings.getByText('Amazon did not answer.')).toBeVisible({ timeout: 20_000 });
});

test('it syncs by itself once a day, sooner after a Doppio that did not answer, and never asks Amazon without one', async ({ site, ext, settings, line }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  const wake = () => ext.inWorker(async () => void (await (globalThis as any).chrome.alarms.create('kindle', { delayInMinutes: 0.01, periodInMinutes: 60 })));
  const due = () =>
    ext.inWorker(async () => {
      const { storage } = (globalThis as any).chrome;
      const { kindle } = await storage.local.get('kindle');
      await storage.local.set({ kindle: { ...kindle, nextAt: Date.now() } });
      return kindle.nextAt - Date.now();
    });

  const before = own(site).length;
  await wake();
  await settings.waitForTimeout(3000);
  expect(own(site).length, 'not due yet').toBe(before);

  expect(await due()).toBeGreaterThan(23 * 3_600_000);
  line.state = 'down';
  await wake();
  await expect(settings.getByText('Doppio did not answer.')).toBeVisible({ timeout: 20_000 });
  expect(own(site).length, 'no reason to ask Amazon').toBe(before);

  expect(await due()).toBeLessThan(3_600_001);
  line.state = 'up';
  await wake();
  await synced(settings);
  expect(own(site).length).toBe(before + 1);
});

test('disconnecting forgets the notebook and keeps the highlights', async ({ site, ext, settings, doppio, dan }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  await settings.getByRole('button', { name: 'Disconnect Kindle' }).click();
  await expect(settings.getByRole('button', { name: 'Connect Kindle' })).toBeVisible();
  const left = await ext.inWorker(async () => {
    const { storage, scripting } = (globalThis as any).chrome;
    return { ...(await storage.local.get('kindle')), scripts: (await scripting.getRegisteredContentScripts()).length };
  });
  expect(left).toEqual({ scripts: 0 });
  expect(await quotes(doppio.url, dan)).toEqual(ALL);
  const before = own(site).length;
  await ext.context.newPage().then((page) => page.goto(NOTEBOOK));
  await settings.waitForTimeout(1500);
  expect(own(site).length).toBe(before);
});

test('someone who connects from another tab does not get the notebook of the one before', async ({ site, ext, line, doppio, dan }) => {
  const [settings, other] = [await ext.context.newPage(), await ext.context.newPage()];
  for (const page of [settings, other]) await page.goto(ext.options);
  await toDoppio(settings, line.url, dan);
  await signIn(ext);
  await connectKindle(settings);
  await expect(settings.getByRole('status')).toContainText('Reading “', { timeout: 20_000 });
  const eve = await invite(doppio.url, dan, 'eve');
  await toDoppio(other, line.url, eve);
  await expect(other.getByRole('button', { name: 'Connect Kindle' })).toBeVisible();
  await expect(settings.getByRole('button', { name: 'Connect Kindle' })).toBeVisible();
  const kept = () => ext.inWorker(async () => (globalThis as any).chrome.storage.local.get('kindle'));
  expect(await kept()).toEqual({});
  const before = own(site).length;
  await connectKindle(settings);
  await settings.waitForTimeout(3000);
  expect(own(site).length, 'nothing is read for a tab that still shows the one before').toBe(before);
  expect(await kept()).toEqual({});
  expect(await quotes(doppio.url, eve)).toEqual([]);
});

test('no cookie and no customer number gets out of the browser', async ({ ext, settings, line }) => {
  await signIn(ext);
  await connectKindle(settings);
  await synced(settings);
  expect(line.sent.some(({ body }) => body.includes('the first line'))).toBe(true);
  for (const secret of ['secret1', ACCOUNT, btoa(ACCOUNT).slice(0, 16)]) expect(JSON.stringify(line.sent)).not.toContain(secret);
  const kept = await ext.inWorker(async () => JSON.stringify(await (globalThis as any).chrome.storage.local.get(null)));
  expect(kept).not.toMatch(/secret1|AFIXTURE/);
});
