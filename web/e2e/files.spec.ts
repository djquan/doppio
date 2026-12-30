import type { Page } from '@playwright/test';
import { authed, signIn } from './support/api.ts';
import { book, dropFiles, paper, saveFiles, scan } from './support/files.ts';
import { expect, installApp, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

const PAPER = 'Reading Pages in Order';
const BOOK = 'The Mill at the Bend';
const dialog = (page: Page) => page.getByRole('dialog', { name: 'Save a link or file' });
const open = async (page: Page, title: string) => {
  await page.getByRole('link', { name: title }).first().click();
  await expect(page.getByRole('heading', { name: title, level: 1 }).first()).toBeVisible();
};
const pagesButton = (page: Page) => page.getByRole('button', { name: 'Original pages' });
const wordsOf = (page: Page, where: string) => page.locator(`${where} mark`).allTextContents().then((t) => t.join('').replace(/\s+/g, ' '));

/** Select from one line on a page to another, as a person does with the pointer or a long press. */
async function selectLines(page: Page, from: string, to: string) {
  await expect(page.locator('.line', { hasText: from }).first()).toBeAttached();
  await page.evaluate(([a, b]) => {
    const lines = [...document.querySelectorAll('.line')];
    const range = document.createRange();
    const [first, last] = [a, b].map((words) => lines.find((l) => l.textContent!.includes(words!))!);
    const letters = (line: Element) => [...line.childNodes].find((n) => n.nodeType === Node.TEXT_NODE && n.textContent)!;
    range.setStart(letters(first!), first!.textContent!.indexOf(a!));
    range.setEnd(letters(last!), last!.textContent!.indexOf(b!) + b!.length);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  }, [from, to]);
}
/** How far down the screen the first place with these words is. */
const topOf = (page: Page, where: string, words: string) =>
  page.evaluate(([w, t]) => {
    const el = [...document.querySelectorAll(w!)].find((e) => e.textContent!.includes(t!));
    return el ? el.getBoundingClientRect().top : null;
  }, [where, words]);
const scrolled = (page: Page) => page.evaluate(() => scrollY);
/** On a phone the bars are gone while a person reads on. They come back on the way up. */
async function showBars(page: Page) {
  await page.evaluate(async () => {
    const drawn = () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));
    await drawn();
    scrollBy(0, -30);
    await drawn();
  });
  await expect.poll(() => page.locator('.reader > .top').evaluate((bar) => bar.getBoundingClientRect().top)).toBe(0);
}
const storedProgress = async (server: { url: string }, title: string) => {
  const api = authed(server.url, await signIn(server.url, 'dan'));
  return (await api.get('/documents')).documents.find((d: { title: string }) => d.title === title).progress as number;
};
/** What this device has stored, when the server cannot be asked. */
const progressHere = (page: Page, title: string) =>
  page.evaluate(async (t) => {
    const { name } = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
    return new Promise<number>((ok) => {
      const opening = indexedDB.open(name!);
      opening.onsuccess = () => {
        const all = opening.result.transaction('documents').objectStore('documents').getAll();
        all.onsuccess = () => {
          opening.result.close();
          ok(all.result.find((d: { title: string }) => d.title === t).progress);
        };
      };
    });
  }, title);

test('a PDF is read as text and as its pages, and a highlight is the same in both', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await expect(page.getByText('Saved to your inbox.')).toBeVisible();
  await expect(dialog(page)).toHaveCount(0);
  await open(page, PAPER);
  await expect(page.locator('.prose p', { hasText: 'A page is made for the eye.' })).toBeVisible();

  await pagesButton(page).click();
  await expect(page.getByLabel('Page 1 of 2').locator('img')).toBeVisible();
  await expect(page.locator('.prose')).toBeHidden();
  await expect.poll(() => page.getByLabel('Page 1 of 2').locator('img').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1600);

  await selectLines(page, 'program could go', 'A paper with two columns');
  await page.getByRole('toolbar', { name: 'Highlight' }).getByRole('button', { name: /green/i }).click();
  // On the page, the end of a line stands for the space.
  await expect.poll(() => wordsOf(page, '.pages')).toBe('program could go from the top to the bottom and be done.A paper with two columns');
  const line = (await page.locator('.line', { hasText: 'program could go' }).boundingBox())!;
  const mark = (await page.locator('.pages mark').first().boundingBox())!;
  expect(Math.abs(mark.x - line.x) + Math.abs(mark.width - line.width)).toBeLessThan(2);

  await pagesButton(page).click();
  await expect.poll(() => wordsOf(page, '.prose')).toBe('program could go from the top to the bottom and be done. A paper with two columns');

  await page.reload();
  await pagesButton(page).click();
  await page.locator('.pages mark').first().click();
  await page.getByRole('button', { name: /remove|delete/i }).click();
  await expect(page.locator('.pages mark')).toHaveCount(0);
});

test('a late reading font keeps the same paragraph in view', async ({ page, context, doppio }) => {
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  await context.route('**/literata-latin-wght-normal-*.woff2', async (route) => {
    await wait;
    await route.continue();
  });
  const words = 'Words are cut as well.';
  const paragraph = page.locator('.prose p', { hasText: words });
  try {
    await setupThroughTheUi(page, doppio);
    await saveFiles(page, paper());
    await open(page, PAPER);
    await paragraph.evaluate((p) => scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 2));
    await expect.poll(() => page.evaluate(() => document.fonts.status)).toBe('loading');
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  } finally {
    release();
  }
  await page.evaluate(() => document.fonts.ready);
  await expect.poll(() => paragraph.evaluate((p) => Math.abs(p.getBoundingClientRect().top - innerHeight / 3))).toBeLessThan(10);
});

test('changing between text and pages keeps the place, and the choice stays', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await open(page, PAPER);
  await page.evaluate(() => document.fonts.ready);
  const words = 'Words are cut as well.';
  await page.locator('.prose p', { hasText: words }).evaluate((p) => scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3));
  await showBars(page);
  await pagesButton(page).click();
  await expect.poll(async () => Math.abs(((await topOf(page, '.line', words)) ?? 1e6) - page.viewportSize()!.height / 3)).toBeLessThan(60);
  await page.reload();
  await expect(page.getByLabel('Page 1 of 2')).toBeVisible();
  await expect(pagesButton(page)).toHaveAttribute('aria-pressed', 'true');
});

test('the pages open at the line the person was at, also when they were open before', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await open(page, PAPER);
  await page.evaluate(() => document.fonts.ready);
  const words = 'Words are cut as well.';
  const paragraph = page.locator('.prose p', { hasText: words });
  for (let time = 0; time < 2; time++) {
    await paragraph.evaluate((p) => scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3));
    await page.waitForTimeout(300);
    await page.keyboard.press('o');
    await expect(page.getByLabel('Page 1 of 2')).toBeVisible();
    await page.waitForTimeout(500);
    expect(Math.abs((await topOf(page, '.line', words))! - page.viewportSize()!.height / 3)).toBeLessThan(20);
    await page.keyboard.press('o');
    await expect(paragraph).toBeVisible();
  }
});

test('going to the pages and back changes neither the line nor the stored place', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await expect(page.getByText('Saved to your inbox.')).toBeVisible();
  await open(page, PAPER);
  const before = await readTo(page, doppio, PAPER, 0.5);
  const at = [await scrolled(page)];
  for (const pressed of ['true', 'false', 'true', 'false']) {
    await page.keyboard.press('o');
    await expect(pagesButton(page)).toHaveAttribute('aria-pressed', pressed);
    // Longer than it takes to save a place.
    await page.waitForTimeout(2000);
    expect(Math.abs((await progressHere(page, PAPER)) - before)).toBeLessThan(0.02);
    if (pressed === 'false') at.push(await scrolled(page));
  }
  const [here, once, twice] = at as [number, number, number];
  // A place is a word, and the line with it goes where the middle of the paragraph was.
  expect(Math.abs(once - here)).toBeLessThan(80);
  expect(Math.abs(twice - once)).toBeLessThan(2);
});

test('the arrow keys scroll the pages, and do not pick a paragraph that nobody sees', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await open(page, PAPER);
  await pagesButton(page).click();
  await expect(page.getByLabel('Page 1 of 2')).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => scrolled(page)).toBeGreaterThan(200);
  await page.keyboard.press('h');
  await expect(page.getByText('Select some text on the page first.')).toBeVisible();
  await page.keyboard.press('ArrowUp');
  await expect.poll(() => scrolled(page)).toBe(0);
});

test('a scan is shown as pages and says why there is no text', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, scan());
  await open(page, 'scan');
  await expect(page.getByTestId('body-notice')).toContainText('This PDF is a scan.');
  await expect(page.getByAltText('Page 1, a picture without text')).toBeVisible();
  await expect(pagesButton(page)).toHaveCount(0);
});

test('a scan resumes on the same printed page after a change of screen size and a backwards move', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, scan(7));
  await installApp(page);
  await open(page, 'scan');
  const sheet = (n: number) => page.getByLabel(`Page ${n} of 7`, { exact: true });
  const read = async (n: number) => {
    await sheet(n).evaluate((el) => scrollBy(0, el.getBoundingClientRect().top - 100));
    await expect.poll(() => progressHere(page, 'scan')).toBeCloseTo((n - 1) / 7, 5);
  };
  await read(4);
  await expect.poll(() => storedProgress(doppio, 'scan')).toBeCloseTo(3 / 7, 5);
  await context.setOffline(true);
  await page.setViewportSize(page.viewportSize()!.width < 500 ? { width: 1280, height: 740 } : { width: 390, height: 844 });
  await page.reload();
  await expect(sheet(4)).toBeInViewport();
  await read(2);
  await page.reload();
  await expect(sheet(2)).toBeInViewport();
  await context.setOffline(false);
  await expect.poll(() => storedProgress(doppio, 'scan')).toBeCloseTo(1 / 7, 5);
  await page.evaluate(() => scrollTo(0, 0));
  await expect.poll(() => storedProgress(doppio, 'scan')).toBe(0);
});

test('a book opens where the person stopped, also after they went back to an earlier chapter', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const pick = async (name: string) => {
    await page.getByRole('button', { name: 'Contents' }).click();
    await page.getByRole('dialog', { name: 'Contents' }).getByRole('button', { name, exact: true }).click();
    await expect.poll(() => topOf(page, '.prose h1, .prose h2, .prose h3', name)).toBeLessThan(120);
  };
  for (const chapter of ['Chapter 5', 'Chapter 3']) {
    const stored = await storedProgress(doppio, BOOK);
    await pick(chapter);
    await page.evaluate(() => scrollBy(0, 200));
    const before = await topOf(page, '.prose p', `This is where ${chapter.toLowerCase()} begins.`);
    await expect.poll(() => storedProgress(doppio, BOOK), { timeout: 10_000 }).not.toBe(stored);
    const now = await storedProgress(doppio, BOOK);
    await page.waitForTimeout(1700);
    await page.goto(`${doppio.url}/#/inbox`);
    await open(page, BOOK);
    await expect.poll(async () => Math.abs(((await topOf(page, '.prose p', `This is where ${chapter.toLowerCase()} begins.`)) ?? 1e6) - before!), { message: `${chapter}, stored ${now}` }).toBeLessThan(60);
  }
  await showBars(page);
  await page.getByRole('button', { name: 'Contents' }).click();
  await expect(page.getByRole('dialog', { name: 'Contents' }).getByRole('button', { name: 'Chapter 3' })).toHaveAttribute('aria-current', 'location');
});

/** Scroll to this part of the page, and wait until the place is saved here and on the server. */
async function readTo(page: Page, server: { url: string }, title: string, part: number): Promise<number> {
  const before = await storedProgress(server, title);
  await page.evaluate((p) => scrollTo(0, p * (document.documentElement.scrollHeight - innerHeight)), part);
  await expect.poll(() => storedProgress(server, title), { timeout: 10_000 }).not.toBe(before);
  return storedProgress(server, title);
}
/** The system hides the app, which is when it saves the place, and shows it again. */
const glance = (page: Page) =>
  page.evaluate(async () => {
    for (const state of ['hidden', 'visible']) {
      Object.defineProperty(document, 'visibilityState', { value: state, configurable: true });
      document.dispatchEvent(new Event('visibilitychange'));
      await new Promise((ok) => setTimeout(ok, 300));
    }
    dispatchEvent(new Event('focus'));
  });

test('a device that only lay there does not undo the reading on another', async ({ page, doppio, browser }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const initial = await readTo(page, doppio, BOOK, 0.2);
  await page.goto(`${doppio.url}/#/inbox`);
  await open(page, BOOK);

  const other = await (await browser.newContext()).newPage();
  let release!: () => void;
  const wait = new Promise<void>((done) => (release = done));
  await other.route('**/api/v1/documents/*/content', async (route) => {
    await wait;
    await route.continue();
  });
  try {
    await signInThroughTheUi(other, doppio, 'dan');
    await open(other, BOOK);
    await expect(other.getByTestId('body-notice')).toHaveText('Loading the article.');
    await other.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  } finally {
    release();
  }
  await expect.poll(() => scrolled(other)).toBeGreaterThan(0);
  await glance(other);
  expect(await progressHere(other, BOOK)).toBe(initial);
  const further = await readTo(other, doppio, BOOK, 0.6);
  expect(further).toBeGreaterThan(0.5);
  await other.context().close();

  const synced = page.waitForResponse((r) => r.url().includes('/api/v1/sync'));
  await glance(page);
  await synced;
  await page.waitForTimeout(300);
  await glance(page);
  await page.waitForTimeout(700);
  expect(await storedProgress(doppio, BOOK)).toBe(further);
  expect(await readTo(page, doppio, BOOK, 0.3)).toBeLessThan(further);
});

test('the last pages of a book are found again, and a book that was read to its end opens at the start', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book(40, 14));
  await open(page, BOOK);
  const near = await readTo(page, doppio, BOOK, 0.985);
  expect(near).toBeGreaterThan(0.97);
  expect(near).toBeLessThan(1);
  const at = await scrolled(page);
  await page.goto(`${doppio.url}/#/inbox`);
  await open(page, BOOK);
  await expect.poll(async () => Math.abs((await scrolled(page)) - at)).toBeLessThan(60);
  expect(await readTo(page, doppio, BOOK, 1)).toBe(1);
  await page.goto(`${doppio.url}/#/inbox`);
  await open(page, BOOK);
  await page.waitForTimeout(500);
  expect(await scrolled(page)).toBe(0);
  await page.goto(`${doppio.url}/#/inbox`);
  await page.waitForTimeout(500);
  expect(await storedProgress(doppio, BOOK)).toBe(1);
});

test('asking for pages that are not on this device keeps the place', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, paper());
  await expect(page.getByText('Saved to your inbox.')).toBeVisible();
  await installApp(page);
  await open(page, PAPER);
  const before = await readTo(page, doppio, PAPER, 0.5);
  await doppio.stop();
  await showBars(page);
  const at = await scrolled(page);
  await pagesButton(page).click();
  await expect(page.getByTestId('body-notice')).toContainText('The original pages are not saved on this device.');
  await page.waitForTimeout(1800);
  await pagesButton(page).click();
  await expect.poll(async () => Math.abs((await scrolled(page)) - at)).toBeLessThan(60);
  await showBars(page);
  await pagesButton(page).click();
  await page.goto(`${doppio.url}/#/inbox`);
  await page.waitForTimeout(500);
  expect(Math.abs((await progressHere(page, PAPER)) - before)).toBeLessThan(0.05);
});

test('a note that is opened right after scrolling does not lose the place before it', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const note = page.locator('.prose a', { hasText: /^1$/ });
  await page.evaluate(() => document.fonts.ready);
  await note.evaluate((n) => {
    n.scrollIntoView({ block: 'center' });
    (n as HTMLAnchorElement).click();
  });
  await expect(page.locator('.prose p', { hasText: 'The river has no name in the book.' })).toBeInViewport();
  await page.goto(`${doppio.url}/#/inbox`);
  await expect.poll(() => storedProgress(doppio, BOOK)).toBeGreaterThan(0.05);
  expect(await storedProgress(doppio, BOOK)).toBeLessThan(0.9);
});

test('a note at the end of a book leads back to where the person was, and does not count as reading', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const note = page.locator('.prose a', { hasText: /^1$/ });
  await note.scrollIntoViewIfNeeded();
  await page.waitForTimeout(1800);
  const [before, stored] = [await scrolled(page), await storedProgress(doppio, BOOK)];
  await note.click();
  await expect(page.locator('.prose p', { hasText: 'The river has no name in the book.' })).toBeInViewport();
  expect(await scrolled(page)).toBeGreaterThan(before + 1000);
  await page.waitForTimeout(1800);
  expect(await storedProgress(doppio, BOOK)).toBe(stored);
  for (const back of [page.getByRole('button', { name: 'Back to where you were' }), page.locator('.prose a', { hasText: 'Back' })]) {
    await back.click();
    expect(Math.abs((await scrolled(page)) - before)).toBeLessThan(2);
    await expect(page.getByRole('button', { name: 'Back to where you were' })).toHaveCount(0);
    await note.click();
  }
});

test('a window that changes its size at a note keeps the way back and the place in the book', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const note = page.locator('.prose a', { hasText: /^1$/ });
  await note.evaluate((n) => n.scrollIntoView({ block: 'center' }));
  await expect.poll(() => storedProgress(doppio, BOOK)).toBeGreaterThan(0.05);
  await page.waitForTimeout(500);
  const stored = await storedProgress(doppio, BOOK);
  await note.click();
  const words = page.locator('.prose p', { hasText: 'The river has no name in the book.' });
  await expect(words).toBeInViewport();
  const { width, height } = page.viewportSize()!;
  for (const wide of [Math.round(width * 0.6), width]) {
    await page.setViewportSize({ width: wide, height });
    await page.waitForTimeout(1800);
    await expect(words).toBeInViewport();
    await expect(page.getByRole('button', { name: 'Back to where you were' })).toBeVisible();
    expect(await storedProgress(doppio, BOOK)).toBe(stored);
  }
  await page.setViewportSize({ width: Math.round(width * 0.6), height });
  await page.getByRole('button', { name: 'Back to where you were' }).click();
  await expect(note).toBeInViewport();
});

test('what cannot be read is refused beside its name, and the rest is saved', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  const text = { name: 'list.txt', mimeType: 'text/plain', buffer: Buffer.from('milk, eggs') };
  const broken = { name: 'broken.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.7 and then nothing') };
  await saveFiles(page, [text, broken, paper()], 'Save for later');
  const row = (name: string) => dialog(page).getByRole('listitem').filter({ hasText: name });
  await expect(row('list.txt')).toContainText('Doppio reads PDF and EPUB files. This is neither.');
  await expect(row('broken.pdf')).toContainText('Doppio cannot read this file. It may be damaged.');
  await expect(row('paper.pdf')).toHaveCount(0);
  await expect(dialog(page).getByRole('button', { name: 'Save to inbox' })).toBeDisabled();
  await dialog(page).getByRole('button', { name: 'Cancel' }).click();
  await page.goto(`${doppio.url}/#/later`);
  await expect(page.getByRole('link', { name: PAPER })).toBeVisible();
});

test('files dropped anywhere are offered to be saved', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await dropFiles(page, [paper(), scan()]);
  await expect(dialog(page).getByRole('listitem')).toHaveCount(2);
  await dialog(page).getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByText('Saved 2 files to your inbox.')).toBeVisible();
  await expect(page.getByRole('link', { name: PAPER })).toBeVisible();
});

test('a file chosen while the server is away is kept in the dialog to try again', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.context().setOffline(true);
  await saveFiles(page, paper());
  await expect(dialog(page)).toContainText('A file can only be saved while you are online.');
  await page.context().setOffline(false);
  await dialog(page).getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByRole('link', { name: PAPER })).toHaveCount(1);
});

test('pinning an entire scan offline finishes on reconnect and restores a missing page', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, scan(12));
  await expect(page.getByText('Saved to your inbox.')).toBeVisible();
  await installApp(page);
  await open(page, 'scan');
  await expect.poll(() => page.getByAltText('Page 1, a picture without text').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1600);
  const api = authed(doppio.url, await signIn(doppio.url, 'dan'));
  const id = (await api.get('/documents')).documents[0].id;
  const lastPage: string = (await api.get(`/documents/${id}/pages`)).pages[11].image_url;
  await context.setOffline(true);
  const menu = page.locator('.reader').getByRole('button', { name: 'More actions' });
  await menu.click();
  const pin = page.getByRole('button', { name: 'Save all PDF pages offline' });
  await expect(pin).toBeVisible();
  await pin.click();
  await expect(page.getByText('PDF pinned. Check page downloads in Reading settings.')).toBeVisible();
  await page.goto(doppio.url + '/#/settings/reading');
  await page.reload();
  const complete = page.getByText('All 12 PDF pages saved', { exact: true });
  await expect(page.getByText(/\d+ of 12 PDF pages saved/)).toBeVisible();
  await expect(complete).toHaveCount(0);
  await context.setOffline(false);
  await expect(complete).toBeVisible({ timeout: 30000 });
  await context.setOffline(true);
  await page.reload();
  await expect(complete).toBeVisible();
  const removed = await page.evaluate(async (url) => {
    const cache = await caches.open('doppio-images');
    return cache.delete(url);
  }, lastPage);
  expect(removed).toBe(true);
  await page.reload();
  await expect(page.getByText('11 of 12 PDF pages saved', { exact: true })).toBeVisible();
  await context.setOffline(false);
  await expect(complete).toBeVisible({ timeout: 30000 });
  await context.setOffline(true);
  await page.goto(doppio.url + '/#/search');
  await page.getByRole('region', { name: 'Pinned offline' }).getByRole('link', { name: /scan/ }).click();
  await page.getByLabel('Page 12 of 12').scrollIntoViewIfNeeded();
  await expect.poll(() => page.getByAltText('Page 12, a picture without text').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1600);
  await showBars(page);
  await menu.click();
  await expect(pin).toHaveCount(0);
  await page.getByRole('button', { name: 'Remove offline pin' }).click();
  await page.goto(doppio.url + '/#/settings/reading');
  await expect(page.getByRole('heading', { name: 'Pinned on this device' })).toHaveCount(0);
});

test('without the server a book opens, and a PDF has the pages that were looked at', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, [paper(), book(), scan(12)]);
  await expect(page.getByText('Saved 3 files to your inbox.')).toBeVisible();
  await installApp(page);
  await open(page, 'scan');
  await expect.poll(() => page.getByAltText('Page 1, a picture without text').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1600);
  await page.goto(`${doppio.url}/#/inbox`);
  await doppio.stop();
  await page.reload();
  await open(page, 'scan');
  await expect.poll(() => page.getByAltText('Page 1, a picture without text').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(1600);
  await page.getByLabel('Page 12 of 12').scrollIntoViewIfNeeded();
  await expect(page.getByLabel('Page 12 of 12')).toContainText('This page is not saved on this device.');
  await page.goto(`${doppio.url}/#/inbox`);
  await open(page, BOOK);
  await expect(page.locator('.prose')).toContainText('This is where chapter 6 begins.');
  await page.goto(`${doppio.url}/#/inbox`);
  await open(page, PAPER);
  await expect(page.locator('.prose')).toContainText('A page is made for the eye.');
  await pagesButton(page).click();
  await expect(page.getByTestId('body-notice')).toContainText('The original pages are not saved on this device.');
});

test('the file can be downloaded as it was', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, book());
  await open(page, BOOK);
  const started = page.waitForEvent('download');
  await page.getByRole('link', { name: 'Download the EPUB' }).click();
  const got = await started;
  expect(got.suggestedFilename()).toBe('the-mill.epub');
  const chunks: Buffer[] = [];
  for await (const chunk of await got.createReadStream()) chunks.push(chunk as Buffer);
  expect(Buffer.concat(chunks).equals(book().buffer)).toBe(true);
});
