import type { Browser, Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { addFeedItems } from './support/library.ts';
import { addMagazine } from './support/magazine.ts';
import { expect, signInThroughTheUi, test as base } from './support/test.ts';

const test = base.extend<{ mag: { sub: string; first: string } }>({ mag: async ({ fx }, use) => use(addMagazine(fx.library)) });
test.skip(({ isMobile }) => isMobile, 'every test here opens its own window');

const row = (page: Page, title: string | RegExp) => page.locator('.list .row').filter({ hasText: title }).first();
const link = (page: Page, title: string | RegExp) => row(page, title).getByRole('link');
const heading = (page: Page, name: string | RegExp) => page.locator('.title h1').filter({ hasText: name });
const top = async (page: Page, title: string | RegExp) => (await row(page, title).boundingBox())!.y;
const pane = (page: Page) => page.locator('[data-pane]');

async function feed(page: Page, fx: Fixture) {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.locator('.list .row').first()).toBeVisible();
  await page.goto(`${fx.url}/#/feed`);
  await expect(row(page, 'Streaming prices')).toBeVisible();
}

async function touchWindow(browser: Browser, width: number, height: number) {
  const ctx = await browser.newContext({ viewport: { width, height }, hasTouch: true, isMobile: true });
  return ctx.newPage();
}

test.describe('with room for two panes', () => {
  test.use({ viewport: { width: 1504, height: 900 } });

  test('the list stays beside the article, and one step back closes it', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(heading(page, 'Streaming prices')).toBeVisible();
    await expect(link(page, 'Streaming prices')).toHaveAttribute('aria-current', 'true');
    await link(page, 'Inside the lab').click();
    await expect(heading(page, 'Inside the lab')).toBeVisible();
    await page.keyboard.press('j');
    await expect(heading(page, 'Inside the lab')).toBeHidden();
    await expect(page.locator('.row [aria-current]')).toHaveCount(1);
    await page.goBack();
    await expect(page.locator('.title h1')).toHaveCount(0);
    expect(new URL(page.url()).hash).toBe('#/feed');
  });

  test('a row stays where it is when its article opens and closes, far down the list', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    const title = 'The best e-readers for reading in bed, on a train, or in the bath, part 2';
    await row(page, title).scrollIntoViewIfNeeded();
    await page.evaluate(() => scrollBy(0, 200));
    const before = await top(page, title);
    await link(page, title).click();
    await expect(heading(page, title)).toBeVisible();
    await expect.poll(async () => Math.abs((await top(page, title)) - before)).toBeLessThan(4);
    await page.getByRole('button', { name: 'Close the article' }).click();
    await expect(page.locator('.title h1')).toHaveCount(0);
    await expect.poll(async () => Math.abs((await top(page, title)) - before)).toBeLessThan(4);
    await expect(link(page, title)).toBeFocused();
  });

  test('scrolling the list leaves the article alone, and the other way around', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(page.locator('.body p').first()).toBeVisible();
    const y = await heading(page, 'Streaming').boundingBox();
    await pane(page).evaluate((el) => (el.scrollTop = 700));
    expect(await heading(page, 'Streaming').boundingBox()).toEqual(y);
    await page.evaluate(() => scrollTo(0, 800));
    expect(await pane(page).evaluate((el) => el.scrollTop)).toBe(700);
  });

  test('archiving goes on with the next article, from the toolbar and from the list', async ({ page, fx, mag: _ }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await link(page, 'The case for slow software').click();
    await expect(heading(page, 'The case for slow software')).toBeVisible();
    await page.locator('.top').getByRole('button', { name: 'Archive' }).click();
    await expect(heading(page, 'One basket, two spouts')).toBeVisible();
    await expect(row(page, 'The case for slow software')).toHaveCount(0);
    await row(page, 'One basket').hover();
    await row(page, 'One basket').getByRole('button', { name: 'Archive' }).click();
    await expect(heading(page, 'A short note about short notes')).toBeVisible();
    await page.keyboard.press('e');
    await expect(page.locator('.title h1')).toHaveCount(0);
  });

  test('the list can be hidden with a key or a button, and stays hidden', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(page.locator('.body p').first()).toBeVisible();
    const wide = (await page.locator('.reader').boundingBox())!.width;
    await page.keyboard.press('[');
    await expect(pane(page)).toHaveCount(0);
    expect((await page.locator('.reader').boundingBox())!.width).toBeGreaterThan(wide + 400);
    await page.reload();
    await expect(page.locator('.body p').first()).toBeVisible();
    await expect(pane(page)).toHaveCount(0);
    await page.getByRole('button', { name: 'List beside the article' }).click();
    await expect(link(page, 'Streaming prices')).toHaveAttribute('aria-current', 'true');
    await expect(link(page, 'Streaming prices')).toBeInViewport();
  });

  test('search results stay beside what they open', async ({ page, fx, mag: _ }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.locator('.list .row').first()).toBeVisible();
    await page.goto(`${fx.url}/#/search?q=dovetail`);
    const hit = page.locator('.hits').getByRole('link', { name: /A better way to cut a dovetail/ });
    await hit.click();
    await expect(heading(page, 'A better way to cut a dovetail')).toBeVisible();
    await expect(hit).toHaveAttribute('aria-current', 'true');
    await page.keyboard.press('[');
    await expect(hit).toHaveCount(0);
    await page.keyboard.press('[');
    await expect(hit).toBeVisible();
    await expect(page.getByRole('searchbox')).not.toBeFocused();
    await page.keyboard.press('u');
    await expect(page.locator('.title h1')).toHaveCount(0);
    expect(new URL(page.url()).hash).toBe('#/search?q=dovetail');
  });

  test('highlights stay beside their article, and each one scrolls to its place', async ({ page, fx, mag: _ }) => {
    await page.setViewportSize({ width: 1504, height: 500 });
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.locator('.list .row').first()).toBeVisible();
    await page.goto(`${fx.url}/#/highlights`);
    await page.locator('.quote', { hasText: 'A note in the margin sits level' }).click();
    const mark = (text: string) => page.locator('.body mark', { hasText: text }).first();
    await expect(mark('A note in the margin sits level')).toBeInViewport();
    await page.locator('.quote', { hasText: 'On a narrow screen' }).click();
    await expect(mark('On a narrow screen')).toBeInViewport();
    await page.goBack();
    expect(new URL(page.url()).hash).toBe('#/highlights');
  });
});

test.describe('small windows and long articles', () => {
  test.use({ viewport: { width: 1000, height: 620 } });

  const editor = (page: Page) => page.getByRole('dialog', { name: 'Edit highlight' });
  const sheet = (page: Page) => page.getByRole('dialog', { name: 'Highlights' });
  const inWindow = async (page: Page, what: ReturnType<typeof editor>) => {
    const box = (await what.boundingBox())!;
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height).toBeLessThanOrEqual(page.viewportSize()!.height);
  };
  async function margins(page: Page, fx: Fixture) {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.locator('.list .row').first()).toBeVisible();
    await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
    await expect(page.locator('.body p').first()).toBeVisible();
  }

  test('a highlight that is not in the text any more can be edited and deleted', async ({ page, fx }) => {
    const lost = [...fx.library.sim.highlights.values()].find((h) => h.value.document_id === fx.library.ids.margins)!;
    lost.value = { ...lost.value, quote: 'words nobody wrote here', anchor: null };
    await margins(page, fx);
    await page.getByRole('button', { name: '3 highlights' }).click();
    await sheet(page).locator('.item', { hasText: 'Not found in the text' }).getByRole('button', { name: 'Edit highlight' }).click();
    await expect(editor(page)).toBeVisible();
    await inWindow(page, editor(page));
    await editor(page).getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByRole('button', { name: '2 highlights' })).toBeVisible();
  });

  test('editing a highlight that is off the screen brings both of them on it', async ({ page, fx }) => {
    await page.setViewportSize({ width: 1000, height: 560 });
    await margins(page, fx);
    const mark = page.locator('.body mark', { hasText: 'On a narrow screen' }).first();
    await expect(mark).not.toBeInViewport();
    await page.getByRole('button', { name: '3 highlights' }).click();
    await sheet(page).locator('.item', { hasText: 'On a narrow screen' }).getByRole('button', { name: 'Edit highlight' }).click();
    await expect(editor(page)).toBeVisible();
    await expect(mark).toBeInViewport();
    await inWindow(page, editor(page));
  });

  test('a long list of highlights fits the window', async ({ page, fx }) => {
    const { sim, ids } = fx.library;
    const one = [...sim.highlights.values()].find((h) => h.value.document_id === ids.margins)!;
    for (let i = 0; i < 20; i++) {
      const id = `01900000-0000-7000-8000-2${String(i).padStart(11, '0')}`;
      sim.highlights.set(id, { ...one, value: { ...one.value, id, note: `Note ${i}` }, rev: ++sim.rev });
    }
    await margins(page, fx);
    await page.getByRole('button', { name: '23 highlights' }).click();
    await expect(sheet(page)).toBeVisible();
    await inWindow(page, sheet(page));
  });

  test('every change of the text size keeps the line a person is at', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    const p = page.locator('.body p', { hasText: 'By the end I had stopped' }).first();
    await expect(p).toBeAttached();
    const at = () => p.evaluate((el) => el.getBoundingClientRect().bottom - innerHeight / 3);
    // Just below the paragraph, where no words are.
    await p.evaluate((el) => scrollBy(0, el.getBoundingClientRect().bottom - innerHeight / 3 + 6));
    await page.waitForTimeout(100);
    await page.getByRole('button', { name: 'Appearance' }).click();
    for (const size of ['Largest', 'Small', 'Large']) {
      await page.getByRole('dialog', { name: 'Appearance' }).getByRole('radio', { name: size, exact: true }).click();
      await page.waitForTimeout(150);
      expect(Math.abs((await at()) + 6), size).toBeLessThan(12);
    }
  });

  test('new articles shown beside an open one leave it where it is, and in the list', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(page.locator('.body p').first()).toBeVisible();
    await expect(link(page, 'Streaming prices')).toHaveAttribute('aria-current', 'true');
    await page.evaluate(() => scrollTo(0, 500));
    addFeedItems(fx.library, 'The Long Pour', 3);
    await page.evaluate(() => dispatchEvent(new Event('online')));
    await page.getByRole('button', { name: '3 new items. Show' }).click();
    await expect(page.getByRole('button', { name: /new item/ })).toHaveCount(0);
    expect(await page.evaluate(() => scrollY)).toBe(500);
    await expect(page.locator(`.list a[href="${new URL(page.url()).hash}"]`)).toHaveAttribute('aria-current', 'true');
    await page.keyboard.press('j');
    await expect(heading(page, 'A better way to cut a dovetail')).toBeVisible();
  });

  test('the way back from another search is the search before it', async ({ page, fx, mag: _ }) => {
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.locator('.list .row').first()).toBeVisible();
    await page.goto(`${fx.url}/#/search?q=dovetail`);
    const hits = page.locator('.hits');
    await hits.getByRole('link', { name: /A better way to cut a dovetail/ }).click();
    await expect(heading(page, 'A better way to cut a dovetail')).toBeVisible();
    await page.getByRole('searchbox').fill('marginalia');
    await expect(hits.getByRole('link', { name: /Marginalia/ }).first()).toBeVisible();
    await page.goBack();
    await expect(page.getByRole('searchbox')).toHaveValue('dovetail');
    await expect(hits.getByRole('link', { name: /A better way to cut a dovetail/ })).toBeVisible();
  });

  test('the list picked in the navigation while reading is the same list on the way back', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(heading(page, 'Streaming prices')).toBeVisible();
    const read = page.locator(`.list a[href="${new URL(page.url()).hash}"]`);
    await expect(read).toHaveCount(1);
    const places = page.getByRole('navigation', { name: 'Places' });
    await places.getByRole('link', { name: /^Feed/ }).click();
    await expect(page.locator('.title h1')).toHaveCount(0);
    await places.getByRole('link', { name: 'Highlights' }).click();
    await expect(page.getByRole('heading', { name: 'Highlights' })).toBeVisible();
    await page.goBack();
    await expect(page.locator('.list .row').first()).toBeVisible();
    await expect(read).toHaveCount(1);
  });

  test('the focus stays in the article or in the list', async ({ page, fx, mag: _ }) => {
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(heading(page, 'Streaming prices')).toBeFocused();
    await link(page, 'A better way').focus();
    await page.keyboard.press('[');
    await expect(pane(page)).toHaveCount(0);
    await expect(heading(page, 'Streaming prices')).toBeFocused();
    await page.keyboard.press('[');
    await link(page, 'A better way').focus();
    await page.keyboard.press('Tab');
    await expect(row(page, 'A better way').getByRole('button').first()).toBeFocused();
    await row(page, 'A better way').getByRole('button', { name: 'Archive' }).focus();
    await page.keyboard.press('Enter');
    await expect(row(page, 'A better way')).toHaveCount(0);
    await expect(link(page, 'Inside the lab')).toBeFocused();
    await expect(heading(page, 'Streaming prices')).toBeVisible();

    await page.goto(`${fx.url}/#/highlights`);
    const quote = page.getByRole('link').filter({ hasText: 'A note in the margin sits level' });
    await quote.click();
    await expect(page.locator('.title h1')).toBeVisible();
    await page.keyboard.press('u');
    await expect(page.locator('.title h1')).toHaveCount(0);
    await expect(quote).toBeFocused();
  });

  test('the bar for a selection is beside it at once, also while the bars were away', async ({ page, fx, mag: _ }) => {
    await page.setViewportSize({ width: 820, height: 620 });
    await feed(page, fx);
    await link(page, 'Streaming prices').click();
    await expect(page.locator('.body p').first()).toBeVisible();
    for (const y of [100, 300, 600]) await page.evaluate((to) => scrollTo(0, to), y).then(() => page.waitForTimeout(50));
    await expect(page.locator('.reader.quiet')).toHaveCount(1);
    const off = await page.evaluate(async () => {
      const p = [...document.querySelectorAll('.body p')].find((el) => el.getBoundingClientRect().top > 200)!;
      getSelection()!.selectAllChildren(p);
      let bar: Element | null = null;
      while (!(bar = document.querySelector('.bar.float'))) await new Promise(requestAnimationFrame);
      return p.getBoundingClientRect().top - bar.getBoundingClientRect().top;
    });
    expect(off).toBeGreaterThan(40);
    expect(off).toBeLessThan(70);
  });
});

test('a message does not cover the buttons of the article', async ({ browser, fx, mag: _ }) => {
  const page = await touchWindow(browser, 704, 880);
  await feed(page, fx);
  await link(page, 'The quiet return').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  await page.keyboard.press('k');
  const toast = page.locator('.toast');
  await expect(toast).toContainText('first article');
  await page.waitForTimeout(250);
  const [box, bar] = [(await toast.boundingBox())!, (await page.locator('.bar').boundingBox())!];
  expect(box.y + box.height).toBeLessThanOrEqual(bar.y);
  await page.context().close();
});

test('Space reads on to the end and then opens the next article', async ({ page, fx, mag: _ }) => {
  await feed(page, fx);
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  await page.keyboard.press('Space');
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(400);
  await page.keyboard.press('Shift+Space');
  await expect.poll(() => page.evaluate(() => scrollY)).toBeLessThan(50);
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await page.keyboard.press('Space');
  await expect(heading(page, 'Streaming prices')).toBeHidden();
  await expect(page.locator('.title h1')).toBeVisible();
  await expect.poll(() => page.evaluate(() => scrollY)).toBe(0);
});

test('the text and its column grow with the window', async ({ page, fx, mag: _ }) => {
  await page.setViewportSize({ width: 1920, height: 1000 });
  await feed(page, fx);
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  const look = () => page.locator('.body').evaluate((el) => ({ size: parseFloat(getComputedStyle(el).fontSize), width: el.clientWidth, pane: el.closest('.reader')!.clientWidth }));
  const wide = await look();
  expect(wide.width / wide.pane).toBeGreaterThan(0.6);
  expect(wide.width / wide.size).toBeLessThan(40);
  await page.setViewportSize({ width: 1024, height: 768 });
  expect((await look()).size).toBeLessThan(wide.size);
  await page.setViewportSize({ width: 1920, height: 1000 });
  for (let i = 0; i < 3; i++) await page.keyboard.press('>');
  await expect.poll(async () => (await look()).width / wide.pane).toBeGreaterThan(0.85);
  await page.keyboard.press('+');
  await expect.poll(async () => (await look()).size).toBeGreaterThan(wide.size);
  await page.reload();
  await expect(page.locator('.body p').first()).toBeVisible();
  expect((await look()).width / wide.pane).toBeGreaterThan(0.85);
});

test('the appearance menu changes the article behind it', async ({ page, fx, mag: _ }) => {
  await feed(page, fx);
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  const size = () => page.locator('.body').evaluate((el) => parseFloat(getComputedStyle(el).fontSize));
  const before = await size();
  await page.getByRole('button', { name: 'Appearance' }).click();
  const menu = page.getByRole('dialog', { name: 'Appearance' });
  await menu.getByRole('radio', { name: 'Largest' }).click();
  await expect.poll(size).toBeGreaterThan(before * 1.2);
  await menu.getByRole('radio', { name: 'Dark' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Appearance' })).toBeFocused();
});

test('a phone that folds: one pane with tabs when closed, two panes with a rail when open, and the same line in both', async ({ browser, fx, mag: _ }) => {
  const page = await touchWindow(browser, 440, 640);
  await feed(page, fx);
  await expect(page.locator('html')).toHaveAttribute('data-nav', 'tabs');
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  await expect(pane(page)).toHaveCount(0);
  const p = page.locator('.body p', { hasText: 'By the end I had stopped' }).first();
  await p.evaluate((el) => scrollBy(0, el.getBoundingClientRect().top - innerHeight / 3 + 20));
  await expect(p).toBeInViewport();
  await page.waitForTimeout(400);

  await page.setViewportSize({ width: 932, height: 650 });
  await expect(link(page, 'Streaming prices')).toHaveAttribute('aria-current', 'true');
  await expect(page.locator('html')).toHaveAttribute('data-nav', 'rail');
  await expect(p).toBeInViewport();
  expect(Math.abs((await p.boundingBox())!.y - (640 / 3 - 20))).toBeLessThan(6);

  await page.setViewportSize({ width: 440, height: 640 });
  await expect(pane(page)).toHaveCount(0);
  await expect(p).toBeInViewport();
  await page.context().close();
});

test('half folded like a book, the list and the article keep off the hinge', async ({ browser, fx, mag: _ }) => {
  const page = await touchWindow(browser, 932, 650);
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 932, height: 650, deviceScaleFactor: 1, mobile: true,
    displayFeature: { orientation: 'vertical', offset: 456, maskLength: 20 }, devicePosture: { type: 'folded' },
  } as never);
  await feed(page, fx);
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  const list = (await pane(page).boundingBox())!;
  const reader = (await page.locator('.reader').boundingBox())!;
  expect(list.x + list.width).toBeCloseTo(456, 0);
  expect(reader.x).toBeCloseTo(476, 0);
  await page.context().close();
});

test('on a touch screen the bars leave while reading on, and come back when looking back', async ({ browser, fx, mag: _ }) => {
  const page = await touchWindow(browser, 390, 760);
  await feed(page, fx);
  await link(page, 'Streaming prices').click();
  await expect(page.locator('.body p').first()).toBeVisible();
  const bar = page.locator('.bar');
  const head = page.locator('.reader .top');
  await expect(bar).toBeInViewport({ ratio: 0.9 });
  for (const y of [100, 300, 600]) await page.evaluate((to) => scrollTo(0, to), y).then(() => page.waitForTimeout(50));
  await expect(bar).not.toBeInViewport();
  await expect(head).not.toBeInViewport();
  await page.evaluate(() => scrollTo(0, 540));
  await expect(bar).toBeInViewport({ ratio: 0.9 });
  await expect(head).toBeInViewport({ ratio: 0.9 });
  await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
  await expect(bar).toBeInViewport({ ratio: 0.9 });
  await page.context().close();
});

test('a row shows the picture of its article, unless there is none to show', async ({ page, fx, mag }) => {
  const doc = fx.library.sim.documents.get(mag.first)!;
  doc.value = { ...doc.value, image_url: '/nowhere.png' };
  await feed(page, fx);
  await expect(row(page, 'A city turned off').first().locator('img')).toBeVisible();
  await expect(row(page, 'Streaming prices').first().locator('img')).toHaveCount(0);
  await expect(row(page, 'The quiet return').first().locator('img')).toHaveCount(0);
});

test('a feed that says its name twice is called by it once', async ({ page, fx, mag }) => {
  await feed(page, fx);
  await expect(row(page, 'Streaming prices').first().locator('.site')).toHaveText('The Circuit');
  await expect(page.locator('nav').getByRole('link', { name: /The Circuit/ })).not.toContainText('Full RSS');
  await page.goto(`${fx.url}/#/feed/${mag.sub}`);
  await expect(page.getByRole('heading', { name: 'The Circuit', exact: true })).toBeVisible();
});

test('going back to the highlights or the results goes back to the same place', async ({ browser, fx, mag: _ }) => {
  const page = await touchWindow(browser, 390, 500);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.locator('.list .row').first()).toBeVisible();
  for (const [hash, item] of [['#/highlights', '.quote'], ['#/search?q=the', '.hits a']] as const) {
    await page.goto(`${fx.url}/${hash}`);
    const last = page.locator(item).nth(6);
    await expect(last).toBeAttached();
    await expect(page.getByText('Untitled')).toHaveCount(0);
    await last.scrollIntoViewIfNeeded();
    await page.evaluate(() => scrollBy(0, 40));
    const y = await page.evaluate(() => scrollY);
    expect(y).toBeGreaterThan(100);
    await last.click();
    await expect(page.locator('.title h1')).toBeVisible();
    await page.goBack();
    await expect.poll(() => page.evaluate(() => scrollY)).toBeCloseTo(y, -1);
  }
  await page.context().close();
});

for (const [name, width, height, touch] of [
  ['small phone', 320, 568, true], ['phone', 390, 760, true], ['Fold 8 closed', 440, 640, true], ['phone on its side', 844, 390, true],
  ['Fold 8 upright', 704, 880, true], ['Fold 8 open', 932, 650, true], ['tablet', 1024, 768, true], ['half a screen', 960, 1000, false],
  ['laptop', 1280, 720, false], ['large window', 1920, 1000, false], ['very wide window', 2560, 1300, false],
] as const) {
  test(`nothing sticks out sideways: ${name}`, async ({ browser, fx, mag: _ }) => {
    const ctx = await browser.newContext({ viewport: { width, height }, hasTouch: touch, isMobile: touch });
    const page = await ctx.newPage();
    const fits = async (what: string) => {
      expect(await page.evaluate(() => document.documentElement.scrollWidth), what).toBe(width);
      const cut = await page.evaluate((w) => [...document.querySelectorAll('button, .open, h1, h2, input')].filter((el) => {
        const b = el.getBoundingClientRect();
        return b.width > 0 && !el.closest('.filters') && (b.left < -1 || b.right > w + 1);
      }).map((el) => el.outerHTML.slice(0, 120)), width);
      expect(cut, what).toEqual([]);
    };
    await feed(page, fx);
    await fits('feed');
    await link(page, 'Streaming prices').first().click();
    await expect(page.locator('.body p').first()).toBeVisible();
    await fits('article');
    for (const [hash, ready] of [['#/highlights', '.quote'], ['#/search?q=the', '.hits li'], ['#/settings/feeds', '.subs li'], ['#/settings/account', 'h2'], ['#/settings/reading', '.choices'], ['#/archive', '.head']]) {
      await page.goto(`${fx.url}/${hash}`);
      await expect(page.locator(ready!).first()).toBeVisible();
      await fits(hash!);
    }
    await ctx.close();
  });
}
