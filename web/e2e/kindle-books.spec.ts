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

test('a book is deleted after a question that says it will not come again, and it does not', async ({ page, doppio, dan }) => {
  await page.goto(`${doppio.url}/#/highlights`);
  await page.getByRole('link', { name: 'Small Gears' }).click();
  await page.getByRole('button', { name: 'More actions' }).click();
  await expect(page.getByRole('button', { name: /Mark as/ }), 'a book is not read here').toHaveCount(0);
  await page.getByRole('button', { name: 'Delete' }).click();
  const ask = page.getByRole('dialog', { name: 'Delete book' });
  await expect(ask).toContainText('The 2 highlights you made in it go too. This cannot be undone, and the book will not come again from Kindle.');
  await ask.getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'Highlights' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Small Gears' })).toHaveCount(0);
  const api = authed(doppio.url, dan);
  await expect.poll(async () => (await api.get('/documents')).documents.length).toBe(1);
  const again = await api.put('/kindle/books/B0SMALLG02', { title: 'Small Gears', author: null, cover_url: null, marker: null, at: Date.now(), highlights: [] });
  expect(again.document).toBeNull();
});

test('the daily review shows passages from Kindle with their author, and a note that stands alone', async ({ page, doppio, dan }) => {
  void dan;
  await page.goto(`${doppio.url}/#/review`);
  const card = page.getByRole('article');
  let alone = 0;
  const authors = new Set<string>();
  for (let i = 1; i <= 5; i++) {
    await expect(page.getByText(`${i} of 5`)).toBeVisible();
    const words = await card.innerText();
    for (const name of ['Ingrid Vale', 'Tomas Reyn']) if (words.includes(name)) authors.add(name);
    if (words.includes('Compare with the chapter on tides.')) {
      alone++;
      await expect(card.locator('blockquote'), 'no empty quote above it').toHaveCount(0);
    }
    await page.getByRole('button', { name: i === 5 ? 'Finish' : 'Next' }).click();
  }
  await expect(page.getByText('That was today’s review')).toBeVisible();
  await page.getByRole('button', { name: 'Review 2 more' }).click();
  for (let i = 6; i <= 7; i++) {
    await expect(page.getByText(`${i} of 7`)).toBeVisible();
    if ((await card.innerText()).includes('Compare with the chapter on tides.')) alone++;
    await page.getByRole('button', { name: i === 7 ? 'Finish' : 'Next' }).click();
  }
  await expect(page.getByText('You have seen everything you kept.')).toBeVisible();
  expect([alone, authors.size]).toEqual([1, 2]);
});
