import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import type { Fixture } from './support/fixture.ts';
import { bodiesStored, expect, signInThroughTheUi, test } from './support/test.ts';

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
    const all = IDBIndex.prototype.getAll;
    IDBIndex.prototype.getAll = function (...args) {
      window.reads.push('index ' + this.name);
      return all.apply(this, args);
    };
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
  await expect.poll(() => bodiesStored(page, id)).toBe(1);
  await quiet(page);
  expect((await reads(page)).filter((r) => /^get(All)? content( |$)/.test(r))).toEqual([]);
});

test('opening a note waits to read other highlights until the tag field is used', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  for (const [id, tag] of [[doc, 'home'], [uuidv7(), 'away']] as const) {
    await api.put(`/documents/${id}`, {
      url: `https://example.com/${tag}`, html: '<article><p>From the shore.</p></article>', tags: [tag], at: 1,
    });
    await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote: 'the shore', tags: ['coast', tag], at: 2 });
  }
  await noteReads(page);
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toHaveCount(2);
  await page.goto(`${doppio.url}/#/read/${doc}`);
  const mark = page.locator('.body mark');
  await expect(mark).toBeVisible();
  const offered = (within: string) => page.locator(`${within} datalist option`).evaluateAll((all) => all.map((o) => (o as HTMLOptionElement).value));
  await page.locator('.byline').getByRole('button', { name: 'Add a tag' }).click();
  await expect.poll(() => offered('.byline')).toEqual(['away']);
  await page.locator('.byline').getByRole('combobox', { name: 'Add a tag' }).blur();

  await page.evaluate(() => (window.reads = []));
  await mark.click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await editor.getByRole('textbox', { name: 'Note' }).fill('Look again at low tide.');
  await quiet(page);
  expect(await reads(page)).not.toContain('getAll highlights');
  expect(await offered('.editor')).toEqual([]);
  await editor.getByRole('combobox', { name: 'Add a tag' }).focus();
  await expect.poll(() => offered('.editor')).toEqual(['away']);
});

test('a hidden phone navigation bar waits to count until the reader closes', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  for (const id of [doc, uuidv7()]) {
    await api.put(`/documents/${id}`, { url: `https://example.com/${id}`, html: '<article><p>By the shore.</p></article>', at: 1 });
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await noteReads(page);
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.getByRole('link', { name: 'Inbox 2 unseen' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${doc}`);
  await expect(page.locator('.body p')).toHaveText('By the shore.');
  await page.reload();
  await expect(page.locator('.body p')).toHaveText('By the shore.');
  await quiet(page);
  expect(await reads(page)).not.toContain('getAll documents');
  await page.goto(`${doppio.url}/#/inbox`);
  await expect(page.getByRole('link', { name: 'Inbox 1 unseen' })).toBeVisible();
});

test('offline search shows a matching tag and keeps whole characters at the edge of a note', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  const note = '前🦉' + '木'.repeat(69) + '針' + '川'.repeat(138) + '🔖後';
  await api.put(`/documents/${doc}`, { url: 'https://example.com/shore', title: 'Morning tide', html: '<article><p>By the shore.</p></article>', at: 1 });
  await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote: 'the shore', note, tags: ['windswept'], at: 2 });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(doppio.url + '/#/search');
  const input = page.getByRole('searchbox');
  await expect(input).toBeVisible();
  await context.setOffline(true);
  const preview = page.locator('.hit.mark .snip');
  await input.fill('wind');
  await expect(preview).toHaveText('windswept');
  await input.fill('針');
  await expect(preview).toHaveText('…' + note.slice(1, -1) + '…');
  await expect(preview.locator('b')).toHaveText('針');
});

test('a slow search that goes offline keeps the local answer without scanning twice', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  await api.put(`/documents/${doc}`, {
    url: 'https://example.com/shore', title: 'Morning tide', html: '<article><p>By the shore.</p></article>', at: 1,
  });
  await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote: 'the shore', note: 'Find the lighthouse', at: 2 });
  await noteReads(page);
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(`${doppio.url}/#/search`);
  await quiet(page);
  await page.evaluate(() => (window.reads = []));
  const disconnect = Promise.withResolvers<void>();
  const scans: string[] = [];
  page.on('worker', (worker) => {
    if (worker.url().includes('search.worker')) scans.push(worker.url());
  });
  await page.route('**/api/v1/search?*', async (route) => {
    await disconnect.promise;
    await route.abort('internetdisconnected');
  });
  await page.getByRole('searchbox').fill('lighthouse');
  const hit = page.locator('.hits .mark');
  try {
    await expect(page.getByText('The server has not answered yet.')).toBeVisible();
    await expect(hit).toContainText('Morning tide');
    await expect(hit).toContainText('Find the lighthouse');
  } finally {
    disconnect.resolve();
  }
  await expect(page.getByText('You are offline, so this only looks at')).toBeVisible();
  await expect(hit).toContainText('Find the lighthouse');
  const lookups = (await reads(page)).filter((r) => r === 'getAll highlights');
  expect(scans).toHaveLength(1);
  expect(lookups).toHaveLength(0);
});

test('unseen totals follow edits in another tab without rereading the library', async ({ page, context, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  for (const id of [doc, uuidv7()]) {
    await api.put('/documents/' + id, { url: 'https://example.org/' + id, at: 1, html: '<p>A walk by the water.</p>' });
  }
  await noteReads(page);
  await signInThroughTheUi(page, doppio, user.username);
  await page.goto(doppio.url + '/#/settings/reading');
  const unseen = (n: number) => page.getByRole('link', { name: 'Inbox ' + n + ' unseen', exact: true });
  await expect(unseen(2)).toBeVisible();
  await page.evaluate(() => (window.reads = []));
  const other = await context.newPage();
  await other.goto(doppio.url + '/#/read/' + doc);
  await expect(other.locator('.body p')).toBeVisible();
  await expect(unseen(1)).toBeVisible();
  await other.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await other.getByRole('button', { name: 'Mark as unseen' }).click();
  await expect(unseen(2)).toBeVisible();
  expect(await reads(page)).toContain('get counts unseen');
  expect((await reads(page)).some((r) => r.startsWith('getAll documents'))).toBe(false);
});

test('an open list follows reading progress and moves without loading the folder again', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  for (const key of [id, uuidv7()]) {
    await api.put('/documents/' + key, { url: 'https://example.org/' + key, at: 1, html: '<p>A walk in the woods.</p>' });
  }
  await noteReads(page);
  await signInThroughTheUi(page, doppio, user.username);
  const row = page.locator('.row[data-id="' + id + '"]');
  await expect(row).toBeVisible();
  await quiet(page);
  expect(await reads(page)).toContain('index by-location');
  await page.evaluate(() => (window.reads = []));
  await api.patch('/documents/' + id, { progress: 0.35, at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(row.locator('.progress i')).toHaveAttribute('style', /width: 35%/);
  await api.patch('/documents/' + id, { location: 'archive', at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(row).toHaveCount(0);
  await expect(page.locator('.row[data-id]')).toHaveCount(1);
  expect(await reads(page)).not.toContain('index by-location');
});
