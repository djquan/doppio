import { chromium, type Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { addFeedItems } from './support/library.ts';
import { launchOptions } from '../playwright.config.ts';
import { expect, installApp, signInThroughTheUi, swipeOver, test } from './support/test.ts';

/** The unseen articles of the feed, newest first. */
const FEED = ['What a commonplace book gets right', 'A better way to cut a dovetail', 'The case against the unread count', 'Water is an ingredient', 'Why my shop smells like linseed'];

const rows = (page: Page, name = 'Feed') => page.getByRole('list', { name, exact: true }).getByRole('listitem');
const article = (page: Page, title: string) => page.getByRole('heading', { level: 1, name: title });
const locationOf = (fx: Fixture, title: string) => [...fx.library.sim.documents.values()].find((d) => d.value.title === title)!.value.location;

const unseenIn = (fx: Fixture, titles: string[]) => titles.filter((t) => [...fx.library.sim.documents.values()].some((d) => d.value.title === t && !d.value.seen));

async function openFeed(page: Page, fx: Fixture) {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/feed`);
  await expect(rows(page).first()).toBeVisible();
}

/** The article is closed, and not only hidden behind the list or beside it. */
async function backInList(page: Page) {
  await expect(page.locator('.reader')).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Feed' })).toBeVisible();
}

/** A window that has no room for a list beside the article. */
const onePane = async (page: Page, isMobile: boolean) => {
  if (!isMobile) await page.setViewportSize({ width: 780, height: 800 });
};

async function openNextAfterMoving(page: Page, fx: Fixture) {
  await page.goto(`${fx.url}/#/settings/reading`);
  await page.getByRole('radio', { name: 'Open the next article' }).click();
}

test('J and K go through the list, and back is one step however far you went', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  for (const title of FEED.slice(1)) {
    await page.keyboard.press('j');
    await expect(article(page, title)).toBeVisible();
  }
  await page.keyboard.press('j');
  await expect(page.getByText('This is the last article in the list.')).toBeVisible();
  await page.keyboard.press('k');
  await expect(article(page, FEED[3]!)).toBeVisible();
  await page.goBack();
  await backInList(page);
  // Everything was opened, so everything is seen, and still where it was.
  await expect(rows(page)).toHaveCount(5);
  await expect(rows(page).getByText('Unseen.')).toHaveCount(0);
  await expect(rows(page).nth(3)).toHaveClass(/focused/);
});

test('a key pressed before the article is on screen still goes to the next one', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await page.locator('.reader').waitFor({ state: 'attached' });
  await page.keyboard.press('j');
  await expect(article(page, FEED[1]!)).toBeVisible();
  await expect(page.getByText('This is the last article in the list.')).toHaveCount(0);
});

test('the buttons for the next and the previous article do the same', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Previous article' })).toBeDisabled();
  await page.getByRole('button', { name: 'Next article' }).click();
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.getByRole('button', { name: `Next ${FEED[2]}` }).click();
  await expect(article(page, FEED[2]!)).toBeVisible();
  await page.getByRole('button', { name: 'Previous article' }).click();
  await expect(article(page, FEED[1]!)).toBeVisible();
});

test('the next article is still known after the page is loaded again', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).nth(1).getByRole('link').click();
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.reload();
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.keyboard.press('j');
  await expect(article(page, FEED[2]!)).toBeVisible();
  await page.keyboard.press('u');
  await expect(rows(page)).toHaveCount(5);
});

test('an article opened from a highlight has no neighbours', async ({ page, fx }) => {
  await openFeed(page, fx);
  await page.goto(`${fx.url}/#/highlights`);
  await expect(page.getByText('Name of the app.')).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await expect(page.locator('.body p').first()).toBeVisible();
  await expect(page.getByRole('button', { name: 'Next article' })).toHaveCount(0);
});

test('archiving goes back to the list, without the article', async ({ page, fx, isMobile }) => {
  await onePane(page, isMobile);
  await openFeed(page, fx);
  await rows(page).nth(1).getByRole('link').click();
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.keyboard.press('e');
  await backInList(page);
  await expect(rows(page)).toHaveCount(4);
  await expect(rows(page).filter({ hasText: FEED[1] })).toHaveCount(0);
  await expect.poll(() => locationOf(fx, FEED[1]!)).toBe('archive');
});

test('with the setting for it, moving an article opens the next one', async ({ page, fx, isMobile }) => {
  await onePane(page, isMobile);
  await openFeed(page, fx);
  await openNextAfterMoving(page, fx);
  await page.reload();
  await page.goto(`${fx.url}/#/feed`);
  await rows(page).nth(1).getByRole('link').click();
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.keyboard.press('l');
  await expect(article(page, FEED[2]!)).toBeVisible();
  await expect.poll(() => locationOf(fx, FEED[1]!)).toBe('later');
  await page.keyboard.press('k');
  await expect(article(page, FEED[0]!)).toBeVisible();
  // The last one has nothing after it, so it goes back.
  await page.keyboard.press('u');
  await rows(page).last().getByRole('link').click();
  await expect(article(page, FEED[4]!)).toBeVisible();
  await page.keyboard.press('e');
  await backInList(page);
});

test('back leads to the same place in a long list', async ({ page, fx }) => {
  addFeedItems(fx.library, 'The Long Pour', 200);
  await openFeed(page, fx);
  const link = page.getByRole('link', { name: 'Number 90', exact: false });
  for (let i = 0; i < 40 && !(await link.count()); i++) {
    await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
    await page.waitForTimeout(50);
  }
  await link.scrollIntoViewIfNeeded();
  await link.click();
  await expect(article(page, 'Number 90')).toBeVisible();
  expect(await page.evaluate(() => scrollY)).toBe(0);
  await page.keyboard.press('u');
  await expect(link).toBeInViewport();
  await link.click();
  await expect(article(page, 'Number 90')).toBeVisible();
  await page.keyboard.press('j');
  await expect(article(page, 'Number 91')).toBeVisible();
  await page.goBack();
  await expect(page.getByRole('link', { name: 'Number 91' })).toBeInViewport();
});

test('archiving from the reader goes on with the article below', async ({ page, fx, isMobile }) => {
  await onePane(page, isMobile);
  addFeedItems(fx.library, 'The Long Pour', 60);
  await openFeed(page, fx);
  for (let i = 0; i < 45; i++) await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  await expect(article(page, 'Number 40')).toBeVisible();
  await page.keyboard.press('e');
  const below = page.getByRole('link', { name: 'Number 41' });
  await expect(below).toBeFocused();
  await expect(below).toBeInViewport();
  await page.keyboard.press('j');
  await expect(page.getByRole('link', { name: 'Number 42' })).toBeFocused();
});

test('archiving twice in a hurry goes back one screen and archives once', async ({ page, fx, isMobile }) => {
  await onePane(page, isMobile);
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  await page.evaluate(() => {
    for (let i = 0; i < 3; i++) document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'e', bubbles: true, cancelable: true }));
  });
  await backInList(page);
  await page.waitForTimeout(300);
  await backInList(page);
  await expect(rows(page)).toHaveCount(4);
  await page.keyboard.press('z');
  await expect(rows(page)).toHaveCount(5);
  await page.keyboard.press('z');
  await expect(page.getByText('Nothing to undo.')).toBeVisible();
});

test('going back wins over a next that was still on its way', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  await page.evaluate(() => {
    for (const key of ['j', 'u']) document.body.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
  });
  await backInList(page);
  await page.waitForTimeout(300);
  await backInList(page);
  await expect(rows(page)).toHaveCount(5);
});

test('a detour to another list keeps the way back', async ({ page, fx }) => {
  addFeedItems(fx.library, 'The Long Pour', 60);
  await openFeed(page, fx);
  for (let i = 0; i < 45; i++) await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  await expect(article(page, 'Number 40')).toBeVisible();
  await page.locator('.byline').getByRole('link', { name: 'The Long Pour' }).click();
  await expect(page.getByRole('heading', { name: 'The Long Pour' })).toBeVisible();
  await page.goBack();
  await expect(article(page, 'Number 40')).toBeVisible();
  await page.keyboard.press('j');
  await expect(article(page, 'Number 41')).toBeVisible();
  await page.goBack();
  await backInList(page);
  await expect(page.getByRole('link', { name: 'Number 41' })).toBeInViewport();
  await expect(rows(page).filter({ hasText: 'Number 40' })).toHaveCount(1);
});

test('M marks an article as unseen, also one that was seen before it was opened', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  await page.keyboard.press('j');
  await expect(article(page, FEED[1]!)).toBeVisible();
  await page.keyboard.press('k');
  await expect(article(page, FEED[0]!)).toBeVisible();
  await page.keyboard.press('m');
  await expect(page.getByText('Marked as unseen.')).toBeVisible();
  await page.waitForTimeout(300);
  await expect.poll(() => [...fx.library.sim.documents.values()].find((d) => d.value.title === FEED[0])!.value.seen).toBe(false);
  // It was in the list before, and it is still there when that is undone.
  await page.keyboard.press('u');
  await expect(rows(page)).toHaveCount(5);
  await page.keyboard.press('z');
  await expect(page.getByText('Undone.')).toBeVisible();
  await expect(rows(page)).toHaveCount(5);
});

test('focus follows from the list to the title and back', async ({ page, fx }) => {
  await openFeed(page, fx);
  await page.keyboard.press('j');
  await page.keyboard.press('Enter');
  await expect(article(page, FEED[0]!)).toBeFocused();
  await page.getByRole('button', { name: 'Next article' }).focus();
  await page.keyboard.press('Enter');
  await expect(article(page, FEED[1]!)).toBeFocused();
  await page.keyboard.press('u');
  await expect(page.getByRole('link', { name: FEED[1] })).toBeFocused();
});

test('holding J opens one article, not the rest of the list', async ({ page, fx }) => {
  await openFeed(page, fx);
  await rows(page).first().getByRole('link').click();
  await expect(article(page, FEED[0]!)).toBeVisible();
  for (let i = 0; i < 12; i++) {
    await page.keyboard.down('j');
    await page.waitForTimeout(30);
  }
  await page.keyboard.up('j');
  await expect(article(page, FEED[1]!)).toBeVisible();
  expect(unseenIn(fx, FEED)).toEqual(FEED.slice(2));
});

test('the reader works on after the browser refused to go any faster', async ({ fx, isMobile }) => {
  test.skip(isMobile, 'the limit is the same in every window');
  // Playwright turns the limit off.
  const browser = await chromium.launch({ ...launchOptions, ignoreDefaultArgs: ['--disable-ipc-flooding-protection'] });
  try {
    const page = await browser.newPage();
    await openFeed(page, fx);
    await rows(page).first().getByRole('link').click();
    await expect(article(page, FEED[0]!)).toBeVisible();
    const before = page.url();
    await page.evaluate(() => {
      for (let i = 0; i < 400; i++) history.replaceState(history.state, '');
    });
    await page.keyboard.press('j');
    await page.waitForTimeout(500);
    expect(page.url(), 'the browser refuses').toBe(before);
    await expect(async () => {
      await page.keyboard.press('j');
      await expect(article(page, FEED[1]!)).toBeVisible({ timeout: 500 });
    }).toPass({ intervals: [1100], timeout: 30_000 });
    await page.keyboard.press('u');
    await backInList(page);
  } finally {
    await browser.close();
  }
});

test('a page saved again offline keeps its neighbours when it turns out to be here already', async ({ page, fx }) => {
  await openFeed(page, fx);
  await installApp(page);
  await page.goto(`${fx.url}/#/later`);
  await expect(rows(page, 'Later').first()).toBeVisible();
  const below = (await rows(page, 'Later').first().locator('.title').textContent())!;
  const known = [...fx.library.sim.documents.values()].find((d) => d.value.title === FEED[3])!.value;
  await fx.down();
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(known.url!);
  await page.getByRole('button', { name: 'Save for later' }).click();
  await expect(rows(page, 'Later').first().locator('.title')).toHaveText(known.url!);
  await rows(page, 'Later').first().getByRole('link').click();
  await expect(page.locator('.reader h1')).toBeVisible();
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(article(page, FEED[3]!)).toBeVisible({ timeout: 15_000 });
  await expect(page).toHaveURL(new RegExp(known.id));
  await page.keyboard.press('j');
  await expect(article(page, below)).toBeVisible();
  await page.keyboard.press('k');
  await expect(article(page, FEED[3]!)).toBeVisible();
  await page.keyboard.press('u');
  await expect(page.getByRole('link', { name: FEED[3] })).toBeFocused();
});

test('the inbox keeps the place also when the app was opened without an address', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(rows(page, 'Inbox').first()).toBeVisible();
  await page.goto('about:blank');
  await page.goto(`${fx.url}/`);
  await expect(rows(page, 'Inbox').first()).toBeVisible();
  await page.getByRole('navigation').getByRole('link', { name: /^Inbox/ }).click();
  await page.keyboard.press('j');
  await page.keyboard.press('j');
  const link = rows(page, 'Inbox').nth(1).getByRole('link').first();
  await expect(link).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('.reader h1')).toBeVisible();
  await page.goBack();
  await expect(link).toBeFocused();
});

test('the keys reach rows that are not drawn yet', async ({ page, fx }) => {
  addFeedItems(fx.library, 'The Long Pour', 200);
  await openFeed(page, fx);
  for (let i = 0; i < 80; i++) await page.keyboard.press('j');
  const link = page.getByRole('link', { name: 'Number 75' });
  await expect(link).toBeFocused();
  await expect(link).toBeInViewport();
});

test('the arrow keys scroll a page that has no list', async ({ page, fx }) => {
  await openFeed(page, fx);
  await page.goto(`${fx.url}/#/settings/reading`);
  await expect(page.getByRole('heading', { name: 'Offline' })).toBeAttached();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await expect.poll(() => page.evaluate(() => scrollY)).toBeGreaterThan(0);
});

test.describe('with a mouse', () => {
  test.skip(({ isMobile }) => isMobile, 'a phone has no pointer');

  test('the row under the pointer is the one the keys act on', async ({ page, fx }) => {
    await openFeed(page, fx);
    await page.keyboard.press('j');
    await rows(page).nth(2).hover();
    await expect(rows(page).nth(2)).toHaveClass(/focused/);
    await page.keyboard.press('e');
    await expect.poll(() => locationOf(fx, FEED[2]!)).toBe('archive');
    await rows(page).nth(1).hover();
    await page.keyboard.press('Enter');
    await expect(article(page, FEED[1]!)).toBeVisible();
  });
});

test.describe('with a finger', () => {
  test.skip(({ isMobile }) => !isMobile, 'swipes are for touch screens');
  const bar = (page: Page) => page.getByRole('toolbar', { name: 'Article' });

  test('a swipe over the bar goes to the next and the previous article', async ({ page, fx }) => {
    await openFeed(page, fx);
    await rows(page).first().getByRole('link').click();
    await expect(article(page, FEED[0]!)).toBeVisible();
    await swipeOver(page, bar(page), -150);
    await expect(article(page, FEED[1]!)).toBeVisible();
    await swipeOver(page, bar(page), 150);
    await expect(article(page, FEED[0]!)).toBeVisible();
    // The finger came down on a button, and that must not press it.
    expect(FEED.map((t) => locationOf(fx, t))).toEqual(Array(5).fill('feed'));
  });

  test('a short swipe over the bar does nothing', async ({ page, fx }) => {
    await openFeed(page, fx);
    await rows(page).first().getByRole('link').click();
    await expect(article(page, FEED[0]!)).toBeVisible();
    await swipeOver(page, bar(page), -40);
    await page.waitForTimeout(300);
    await expect(article(page, FEED[0]!)).toBeVisible();
    expect(locationOf(fx, FEED[0]!)).toBe('feed');
  });

  test('a tap beside a sheet closes it and presses nothing below', async ({ page, fx }) => {
    await openFeed(page, fx);
    const link = (await rows(page).first().getByRole('link').boundingBox())!;
    const mark = (await rows(page).first().getByRole('button', { name: 'Mark as seen' }).boundingBox())!;
    for (const over of [link, mark]) {
      await rows(page).nth(3).getByRole('button', { name: 'More actions' }).tap();
      await expect(page.getByRole('dialog')).toBeVisible();
      await page.waitForTimeout(250);
      await page.touchscreen.tap(over.x + over.width / 2, over.y + over.height / 2);
      await expect(page.getByRole('dialog')).toHaveCount(0);
      await page.waitForTimeout(300);
      await backInList(page);
      await expect(rows(page)).toHaveCount(5);
      await expect(rows(page).getByText('Unseen.')).toHaveCount(5);
    }
  });

  test('a swipe over a saved article archives it or keeps it for later', async ({ page, fx }) => {
    await signInThroughTheUi(page, fx, 'dan');
    const inbox = rows(page, 'Inbox');
    await expect(inbox).toHaveCount(3);
    const [first, second] = await inbox.locator('.title').allTextContents();
    await swipeOver(page, inbox.first(), -60);
    await expect(inbox).toHaveCount(3);
    await swipeOver(page, inbox.first(), -160);
    await expect.poll(() => locationOf(fx, first!)).toBe('archive');
    await expect(inbox).toHaveCount(2);
    await swipeOver(page, inbox.first(), 160);
    await expect.poll(() => locationOf(fx, second!)).toBe('later');
    await expect(page).toHaveURL(/#\/inbox$|\/$/);
  });

  test('a swipe over an article in the feed marks it as seen', async ({ page, fx }) => {
    await openFeed(page, fx);
    await swipeOver(page, rows(page).first(), -160);
    await expect(rows(page)).toHaveCount(4);
    await page.getByRole('status').getByRole('button', { name: 'Undo' }).click();
    await expect(rows(page)).toHaveCount(5);
    expect(locationOf(fx, FEED[0]!)).toBe('feed');
  });
});
