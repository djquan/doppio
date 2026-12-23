import { authed, setupAdmin, type Account } from './support/api.ts';
import { addBooks, startCovers } from './support/books.ts';
import { expect, signInThroughTheUi, test as base } from './support/test.ts';

const test = base.extend<{ dan: Account }>({
  dan: async ({ doppio, browser, page }, use) => {
    const dan = await setupAdmin(doppio.url, doppio.setupToken);
    const covers = await startCovers(browser);
    await addBooks(doppio.url, dan, covers.url);
    await signInThroughTheUi(page, doppio, 'dan');
    await use(dan);
    await covers.stop();
  },
});

test('a book stands among the highlights with its cover, author and passages in the order of the text', async ({ page, doppio, dan }) => {
  void dan;
  await page.goto(`${doppio.url}/#/highlights`);
  const harbor = page.locator('section', { has: page.getByRole('heading', { name: /^The Harbor Clock/ }) });
  await expect(harbor).toContainText('Ingrid Vale');
  await expect(harbor.locator('.foot .num')).toHaveText(['Location 3', 'Location 28', 'Location 28', 'Location 407', 'Location 3,034']);
  await expect(harbor.getByRole('link', { name: 'Compare with the chapter on tides.' }), 'a note without a quote can be opened too').toBeVisible();
  await expect.poll(() => harbor.locator('img').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
});

test('a book opens at the highlight that was picked, and a note is edited there', async ({ page, doppio, dan }) => {
  await page.goto(`${doppio.url}/#/highlights`);
  await page.getByRole('link', { name: /^What we call precision/ }).click();
  const book = page.getByRole('list', { name: 'Highlights in this book' });
  await expect(book.getByRole('button', { name: /^What we call precision/ })).toBeInViewport();
  await expect(page.getByRole('heading', { level: 1, name: /^The Harbor Clock/ })).toBeAttached();
  await expect(page.getByText('5 highlights from Kindle')).toBeAttached();
  await expect(page.getByText('Not found in the text')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Archive' }), 'a book is in no list that it could leave').toHaveCount(0);
  await expect(book.locator('.foot .num')).toHaveText(['Location 3', 'Location 28', 'Location 28', 'Location 407', 'Location 3,034']);

  const second = book.getByRole('button', { name: /^The bell was rung/ });
  await second.click();
  await page.getByRole('textbox', { name: 'Note' }).fill('the commons, again');
  await page.getByRole('button', { name: 'Done' }).click();
  await expect(second).toContainText('the commons, again');
  await expect(second).toBeFocused();
  await expect.poll(async () => (await authed(doppio.url, dan).get('/highlights?limit=50')).highlights.map((h: any) => h.note)).toContain('the commons, again');

  await second.click();
  await page.getByRole('button', { name: 'Delete' }).click();
  await expect(second).toHaveCount(0);
});

test('a book is in none of the lists of things to read, and search finds it by author and passage', async ({ page, doppio, dan }) => {
  void dan;
  await page.goto(`${doppio.url}/#/archive`);
  await expect(page.getByRole('heading', { name: 'Archive' })).toBeVisible();
  await expect(page.getByText('Small Gears')).toHaveCount(0);
  await page.goto(`${doppio.url}/#/search?q=reyn`);
  await page.getByRole('link', { name: /Small Gears.*Tomas Reyn/ }).click();
  await expect(page.getByRole('list', { name: 'Highlights in this book' }).getByRole('listitem')).toHaveCount(2);
  await page.goto(`${doppio.url}/#/search?q=patience`);
  await expect(page.getByRole('link', { name: /Oil is patience, sold by the can/ })).toBeVisible();
});

test('keys that move or mark an article do nothing to a book', async ({ page, doppio, dan, isMobile }) => {
  test.skip(isMobile, 'no keyboard');
  await page.goto(`${doppio.url}/#/highlights`);
  await page.getByRole('link', { name: 'Small Gears' }).click();
  await expect(page.getByRole('list', { name: 'Highlights in this book' })).toBeVisible();
  for (const key of ['l', 'i', 'h', 'n']) await page.keyboard.press(key);
  await page.waitForTimeout(500);
  await expect(page.getByRole('heading', { level: 1, name: 'Small Gears' })).toBeVisible();
  const { documents } = await authed(doppio.url, dan).get('/documents');
  expect(documents.map((d: any) => d.location)).toEqual(['archive', 'archive']);
});
