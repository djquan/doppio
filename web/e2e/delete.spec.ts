import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, invite, setupAdmin, signIn } from './support/api.ts';
import { book, saveFiles } from './support/files.ts';
import { expect, installApp, setupThroughTheUi, signInThroughTheUi, signOutThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const SHOT = 'One basket, two spouts: how a double shot is pulled';
const BOOK = 'The Mill at the Bend';

const rows = (page: Page) => page.getByRole('list', { name: 'Inbox' }).getByRole('listitem');
const row = (page: Page, title: string) => rows(page).filter({ hasText: title });
const question = (page: Page) => page.getByRole('dialog', { name: 'Delete article' });
const title = (page: Page, name: string) => page.locator('.title h1').filter({ hasText: name });

async function askInList(page: Page, name: string) {
  await row(page, name).hover();
  await row(page, name).getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('dialog', { name: `Actions for ${name}` }).getByRole('button', { name: 'Delete' }).click();
}
async function askInReader(page: Page, name: string) {
  await page.locator('.top').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('dialog', { name: `Actions for ${name}` }).getByRole('button', { name: 'Delete' }).click();
}
const yes = (page: Page) => question(page).getByRole('button', { name: 'Delete' }).click();

/** Everything that was on screen at any time, also if it was gone a moment later. */
async function watchWords(page: Page) {
  await page.evaluate(() => {
    const seen: string[] = ((window as any).seen = []);
    new MutationObserver((all) => all.forEach((m) => m.addedNodes.forEach((n) => seen.push(n.textContent ?? '')))).observe(document.body, { childList: true, subtree: true });
  });
  return () => page.evaluate(() => ((window as any).seen as string[]).join('\n'));
}

test('a question about deleting an article stays with the person who asked', async ({ page, context, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const sam = await invite(doppio.url, dan, 'sam');
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  await api.put(`/documents/${id}`, { url: 'https://example.org/notes', title: FIRST, html: `<p>${FIRST}</p>`, at: Date.now() });
  await signInThroughTheUi(page, doppio, dan.username);
  await askInList(page, FIRST);
  await expect(question(page)).toContainText(FIRST);

  const other = await context.newPage();
  await signOutThroughTheUi(other, doppio.url);
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await signInThroughTheUi(other, doppio, sam.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(question(page)).toHaveCount(0);
  await expect(page.getByText(FIRST)).toHaveCount(0);
  expect((await api.get(`/documents/${id}`)).title).toBe(FIRST);
});

test('an article is deleted from the list only after a yes, with its highlights and without a way back', async ({ page, fx }) => {
  const { sim, ids } = fx.library;
  const marks = [...sim.highlights.values()].filter((h) => h.value.document_id === ids.first).length;
  expect(marks).toBeGreaterThan(1);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(rows(page)).toHaveCount(3);

  await askInList(page, FIRST);
  await expect(question(page)).toContainText(`Delete “${FIRST}”?`);
  await expect(question(page)).toContainText(`The ${marks} highlights you made in it go too. This cannot be undone.`);
  await question(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(question(page)).toHaveCount(0);
  await expect(rows(page)).toHaveCount(3);
  expect(sim.requests.filter((r) => r.startsWith('DELETE'))).toEqual([]);

  await askInList(page, FIRST);
  await yes(page);
  await expect(rows(page)).toHaveCount(2);
  await expect(row(page, FIRST)).toHaveCount(0);
  await expect(page.getByText('Deleted.', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveCount(0);
  await expect.poll(() => sim.documents.has(ids.first)).toBe(false);
  expect([...sim.highlights.values()].filter((h) => h.value.document_id === ids.first)).toEqual([]);
  expect(sim.requests.filter((r) => r.startsWith('DELETE'))).toHaveLength(1);
  await page.reload();
  await expect(rows(page)).toHaveCount(2);
});

test('after a deletion the key for undo does not take back something older', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(rows(page)).toHaveCount(3);
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  await expect(rows(page)).toHaveCount(2);
  await page.keyboard.press('#');
  await yes(page);
  await expect(rows(page)).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveCount(0);
  await page.keyboard.press('z');
  await expect(page.getByText('Nothing to undo.')).toBeVisible();
  await expect(rows(page)).toHaveCount(1);
});

test('from the keyboard, a list goes on with the next article, and Escape keeps the one that was asked about', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(rows(page)).toHaveCount(3);
  const names = await rows(page).locator('.title').allTextContents();
  await page.keyboard.press('j');
  await page.keyboard.press('Delete');
  await expect(question(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(question(page)).toHaveCount(0);
  await expect(rows(page)).toHaveCount(3);
  await page.keyboard.press('#');
  await expect(question(page)).toContainText(names[0]!);
  await page.keyboard.press('Enter');
  await expect(rows(page)).toHaveCount(2);
  await expect(row(page, names[1]!).getByRole('link')).toBeFocused();
});

test('the article that is read is deleted from its menu, and the list comes back without a complaint', async ({ page, fx }) => {
  const { sim, ids } = fx.library;
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect(title(page, FIRST)).toBeVisible();
  const words = await watchWords(page);
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight / 2));
  await page.evaluate(() => scrollBy(0, -60));
  await askInReader(page, FIRST);
  await yes(page);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(rows(page)).toHaveCount(2);
  await expect.poll(() => sim.documents.has(ids.first)).toBe(false);
  await page.waitForTimeout(2000);
  const seen = await words();
  expect(seen).toContain('Deleted.');
  expect(seen).not.toContain('not in your library');
  expect(seen).not.toContain('refused');
});

test('the address of a deleted article says that it is gone', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect(title(page, FIRST)).toBeVisible();
  const address = page.url();
  await askInReader(page, FIRST);
  await yes(page);
  await expect(rows(page)).toHaveCount(2);
  await page.evaluate((to) => void (location.href = to), address);
  await expect(page.getByRole('heading', { name: 'This article is not in your library' })).toBeVisible();
});

test('an article that is deleted on another device while it is read is not argued about', async ({ page, fx }) => {
  const { sim, ids } = fx.library;
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: SHOT }).click();
  await expect(title(page, SHOT)).toBeVisible();
  await expect.poll(() => sim.documents.get(ids.shot)!.value.seen).toBe(true);
  const words = await watchWords(page);
  sim.external.deleteDocument(ids.shot);
  const before = sim.requests.length;
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await expect.poll(() => sim.requests.slice(before)).toContain(`PATCH /documents/${ids.shot}`);
  await expect(page.getByRole('heading', { name: 'This article is not in your library' })).toBeVisible();
  expect(await words()).not.toContain('refused');
});

test('a deletion without a connection holds, and reaches the server later', async ({ page, fx }) => {
  const { sim, ids } = fx.library;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(rows(page)).toHaveCount(3);
  await installApp(page);
  await expect(rows(page)).toHaveCount(3);
  await fx.down();
  await askInList(page, FIRST);
  await yes(page);
  await expect(rows(page)).toHaveCount(2);
  await page.reload();
  await expect(rows(page)).toHaveCount(2);
  expect(sim.documents.has(ids.first)).toBe(true);
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => sim.documents.has(ids.first), { timeout: 20_000 }).toBe(false);
  await expect(rows(page)).toHaveCount(2);
});

test.describe('beside the list', () => {
  test.skip(({ isMobile }) => isMobile, 'one screen at a time');
  test.use({ viewport: { width: 1504, height: 900 } });

  test('deleting the open article from its row opens the next one, and another row leaves it open', async ({ page, fx }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(rows(page)).toHaveCount(3);
    const names = await rows(page).locator('.title').allTextContents();
    await row(page, names[0]!).getByRole('link').click();
    await expect(title(page, names[0]!)).toBeVisible();
    await askInList(page, names[2]!);
    await yes(page);
    await expect(rows(page)).toHaveCount(2);
    await expect(title(page, names[0]!)).toBeVisible();
    await askInList(page, names[0]!);
    await yes(page);
    await expect(title(page, names[1]!)).toBeVisible();
    await expect(rows(page)).toHaveCount(1);
    await page.keyboard.press('#');
    await yes(page);
    await expect(page.locator('.title h1')).toHaveCount(0);
    await expect(page.getByText('Nothing in your inbox.')).toBeVisible();
  });

  test('search does not list what was deleted from it, also while the server does not know yet', async ({ page, fx }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(rows(page)).toHaveCount(3);
    await page.goto(`${fx.url}/#/search?q=basket`);
    const hits = page.locator('.hits').getByRole('link');
    await hits.filter({ hasText: SHOT }).first().click();
    await expect(title(page, SHOT)).toBeVisible();
    await page.keyboard.press('#');
    await yes(page);
    await expect(page.locator('.title h1')).toHaveCount(0);
    await expect(hits.filter({ hasText: SHOT })).toHaveCount(0);
    await expect(page.getByText(/Nothing matches/)).toBeVisible();
  });
});

test('a deleted book is gone with its file and its highlight on every device, and can be sent again', async ({ page, doppio, browser }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  const link = page.getByRole('link', { name: BOOK });
  await link.click();
  await expect(title(page, BOOK)).toBeVisible();
  await expect(page.locator('.prose p').first()).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('h');
  await expect(page.locator('.prose mark').first()).toBeVisible();
  const api = authed(doppio.url, await signIn(doppio.url, 'dan'));
  await expect.poll(async () => (await api.get('/highlights')).highlights.length).toBe(1);
  const { id } = (await api.get('/documents')).documents[0];
  const file = () => page.evaluate(async (path) => (await fetch(path, { cache: 'no-store' })).status, `/api/v1/documents/${id}/file`);
  expect(await file()).toBe(200);

  const other = await (await browser.newContext()).newPage();
  await signInThroughTheUi(other, doppio, 'dan');
  await expect(other.getByRole('link', { name: BOOK })).toBeVisible();

  await page.evaluate(() => scrollTo(0, 0));
  await askInReader(page, BOOK);
  await expect(question(page)).toContainText('The highlight you made in it goes too.');
  await yes(page);
  await expect(link).toHaveCount(0);
  await expect.poll(async () => (await api.get('/documents')).documents).toEqual([]);
  expect((await api.get('/highlights')).highlights).toEqual([]);
  expect(await file()).toBe(404);
  await other.evaluate(() => dispatchEvent(new Event('focus')));
  await expect(other.getByRole('link', { name: BOOK })).toHaveCount(0);
  await other.context().close();

  await page.goto(`${doppio.url}/#/inbox`);
  await saveFiles(page, book());
  await expect(link).toBeVisible();
  expect((await api.get('/documents')).documents[0].id).not.toBe(id);
});
