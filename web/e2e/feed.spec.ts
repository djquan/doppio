import type { Locator, Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { addFeedItems, changeDocument } from './support/library.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const rows = (page: Page) => page.getByRole('main').getByRole('list').getByRole('listitem');
const unseenOnServer = (fx: Fixture) => [...fx.library.sim.documents.values()].filter((d) => d.value.location === 'feed' && !d.value.seen).length;
const subId = (fx: Fixture, title: string) => [...fx.library.sim.subscriptions.values()].find((s) => s.value.title === title)!.value.id;

async function openFeed(page: Page, fx: Fixture, rest = '') {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/feed${rest}`);
  await expect(rows(page).first()).toBeVisible();
}

async function choose(page: Page, row: Locator, action: string) {
  await row.getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('dialog').getByRole('button', { name: action, exact: true }).click();
}

/** The feeds are in the sidebar on a wide screen and behind a button on a phone. */
async function pick(page: Page, isMobile: boolean, name: string) {
  if (isMobile) await page.getByRole('button', { name: /^(All feeds|Change feed)$/ }).click();
  const place = isMobile ? page.getByRole('dialog', { name: 'Choose a feed' }) : page.getByRole('navigation', { name: 'Places' });
  await place.getByRole('list', { name: 'Feeds' }).getByRole('link', { name }).click();
}

test('unseen and seen articles have a tab each, and an article changes tabs when it is marked', async ({ page, fx }) => {
  await openFeed(page, fx);
  await expect(rows(page)).toHaveCount(5);
  const title = (await rows(page).first().locator('.title').textContent())!;
  await rows(page).first().getByRole('button', { name: 'Mark as seen' }).click();
  await expect(rows(page)).toHaveCount(4);
  await page.getByRole('link', { name: 'Seen', exact: true }).click();
  await expect(rows(page)).toHaveCount(2);
  await rows(page).filter({ hasText: title }).getByRole('button', { name: 'Mark as unseen' }).click();
  await expect(rows(page)).toHaveCount(1);
  await page.getByRole('link', { name: 'Unseen', exact: true }).click();
  await expect(rows(page).first()).toContainText(title);
  await expect(rows(page)).toHaveCount(5);
});

test('everything can be marked as seen at once, and taken back at once', async ({ page, fx }) => {
  await openFeed(page, fx);
  await page.getByRole('button', { name: 'Mark all as seen' }).click();
  await expect(page.getByText('You have seen everything.')).toBeVisible();
  await expect.poll(() => unseenOnServer(fx)).toBe(0);
  await page.getByRole('status').filter({ hasText: 'Marked 5 items as seen.' }).getByRole('button', { name: 'Undo' }).click();
  await expect(rows(page)).toHaveCount(5);
  await expect.poll(() => unseenOnServer(fx)).toBe(5);
  await page.keyboard.press('Shift+M');
  await expect.poll(() => unseenOnServer(fx)).toBe(0);
});

test('everything above or below an article can be marked as seen', async ({ page, fx }) => {
  await openFeed(page, fx);
  const titles = await rows(page).locator('.title').allTextContents();
  await choose(page, rows(page).nth(1), 'Mark all above as seen');
  await expect(rows(page)).toHaveCount(4);
  await choose(page, rows(page).nth(1), 'Mark all below as seen');
  await expect(rows(page)).toHaveCount(2);
  expect(await rows(page).locator('.title').allTextContents()).toEqual(titles.slice(1, 3));
  await expect.poll(() => unseenOnServer(fx)).toBe(2);
});

test('the menu of an article moves it, and the keys go on from there', async ({ page, fx }) => {
  await openFeed(page, fx);
  const titles = await rows(page).locator('.title').allTextContents();
  const place = (title: string) => [...fx.library.sim.documents.values()].find((d) => d.value.title === title)!.value.location;
  await choose(page, rows(page).first(), 'Move to inbox');
  await expect.poll(() => place(titles[0]!)).toBe('inbox');
  await choose(page, rows(page).first(), 'Archive');
  await expect.poll(() => place(titles[1]!)).toBe('archive');
  await rows(page).first().getByRole('button', { name: 'More actions' }).click();
  await page.keyboard.press('Escape');
  await expect(rows(page).first().getByRole('button', { name: 'More actions' })).toBeFocused();
  await page.keyboard.press('z');
  await expect(rows(page)).toHaveCount(4);
  await expect(rows(page).first()).toContainText(titles[1]!);
});

test('marking all in one folder leaves the other feeds alone', async ({ page, fx, isMobile }) => {
  await openFeed(page, fx);
  await pick(page, isMobile, 'Making');
  await expect(page.getByRole('heading', { name: 'Making' })).toBeVisible();
  await expect(rows(page)).toHaveCount(2);
  await page.getByRole('button', { name: 'Mark all as seen' }).click();
  await expect.poll(() => unseenOnServer(fx)).toBe(3);
  await pick(page, isMobile, 'Slow Reader Weekly');
  await expect(page.getByRole('heading', { name: 'Slow Reader Weekly' })).toBeVisible();
  await expect(rows(page)).toHaveCount(2);
});

test('next and previous stay inside the feed that is open', async ({ page, fx }) => {
  await openFeed(page, fx, `/${subId(fx, 'Bench Notes')}`);
  await rows(page).first().getByRole('link').click();
  await expect(page.getByRole('heading', { level: 1, name: 'A better way to cut a dovetail' })).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByRole('heading', { level: 1, name: 'Why my shop smells like linseed' })).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByText('This is the last article in the list.')).toBeVisible();
});

test('a feed with a problem says which', async ({ page, fx, isMobile }) => {
  await openFeed(page, fx);
  await pick(page, isMobile, 'Gone Fishing');
  await expect(page.getByText('The feed address answered 404 three times in a row.')).toBeVisible();
});

test('a folder that was closed stays closed', async ({ page, fx, isMobile }) => {
  await openFeed(page, fx);
  const tree = page.getByRole('list', { name: 'Feeds' }).filter({ visible: true });
  if (isMobile) await page.getByRole('button', { name: 'All feeds' }).click();
  await expect(tree.getByRole('link', { name: 'Bench Notes' })).toBeVisible();
  await tree.getByRole('button', { name: 'Feeds in Making' }).click();
  await expect(tree.getByRole('link', { name: 'Bench Notes' })).toHaveCount(0);
  await page.reload();
  if (isMobile) await page.getByRole('button', { name: 'All feeds' }).click();
  await expect(tree.getByRole('link', { name: 'Slow Reader Weekly' })).toBeVisible();
  await expect(tree.getByRole('link', { name: 'Bench Notes' })).toHaveCount(0);
});

test('a feed can be renamed, moved and unfollowed from its own page', async ({ page, fx }) => {
  const id = subId(fx, 'Bench Notes');
  await openFeed(page, fx, `/${id}`);
  await page.getByRole('button', { name: 'Edit feed' }).click();
  await page.getByLabel('Name').fill('Workshop');
  await page.getByLabel('Folder').fill('Reading');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Workshop' })).toBeVisible();
  await expect.poll(() => fx.library.sim.subscriptions.get(id)!.value).toMatchObject({ title: 'Workshop', folder: 'Reading' });

  await page.getByRole('button', { name: 'Edit feed' }).click();
  await page.getByRole('button', { name: 'Unfollow', exact: true }).click();
  await page.getByRole('button', { name: 'Unfollow Workshop' }).click();
  await expect(page.getByRole('heading', { name: 'Feed', exact: true })).toBeVisible();
  await expect.poll(() => fx.library.sim.subscriptions.has(id)).toBe(false);
});

test('new articles wait until they are asked for, and the list does not move', async ({ page, fx }) => {
  await openFeed(page, fx);
  const before = await rows(page).locator('.title').allTextContents();
  const seen = [...fx.library.sim.documents.values()].find((d) => d.value.title === 'Notes on a year of paper')!.value;
  changeDocument(fx.library, seen.id, { seen: false, sort_at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const more = page.getByRole('button', { name: '1 new item. Show' });
  await expect(more).toBeVisible();
  expect(await rows(page).locator('.title').allTextContents()).toEqual(before);
  await more.click();
  await expect(rows(page).first()).toContainText('Notes on a year of paper');
  await expect(rows(page)).toHaveCount(6);
});

test('undoing a mark on everything brings the list back, also while new articles wait', async ({ page, fx }) => {
  await openFeed(page, fx);
  const old = [...fx.library.sim.documents.values()].find((d) => d.value.title === 'Notes on a year of paper')!.value;
  changeDocument(fx.library, old.id, { seen: false, sort_at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('button', { name: '1 new item. Show' })).toBeVisible();
  await page.keyboard.press('Shift+M');
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page)).toContainText('Notes on a year of paper');
  await page.keyboard.press('z');
  await expect(rows(page)).toHaveCount(6);
});

test('undo leaves alone what was changed on another device since', async ({ page, fx }) => {
  await openFeed(page, fx);
  const docs = () => [...fx.library.sim.documents.values()].map((d) => d.value);
  const title = (await rows(page).first().locator('.title').textContent())!;
  const it = () => docs().find((d) => d.title === title)!;
  await page.keyboard.press('Shift+M');
  await expect.poll(() => unseenOnServer(fx)).toBe(0);
  changeDocument(fx.library, it().id, { location: 'later' });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('navigation').getByRole('link', { name: 'Later 2 unseen' })).toBeVisible();
  await expect.poll(() => page.evaluate(async (id) => {
    const { name } = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
    return new Promise((ok) => {
      const open = indexedDB.open(name!);
      open.onsuccess = () => {
        const got = open.result.transaction('documents').objectStore('documents').get(id);
        got.onsuccess = () => (open.result.close(), ok(got.result.location));
      };
    });
  }, it().id)).toBe('later');
  await page.keyboard.press('z');
  await expect(rows(page)).toHaveCount(4);
  await expect.poll(() => unseenOnServer(fx)).toBe(4);
  expect(it()).toMatchObject({ location: 'later', seen: true });
});

test('a large list is marked and taken back in a few requests', async ({ page, fx }) => {
  addFeedItems(fx.library, 'The Long Pour', 1500);
  await openFeed(page, fx);
  await expect(page.getByText('1505 unseen', { exact: true })).toBeVisible();
  const before = fx.library.sim.requests.filter((r) => !r.startsWith('GET')).length;
  await page.keyboard.press('Shift+M');
  await expect.poll(() => unseenOnServer(fx)).toBe(0);
  await page.keyboard.press('z');
  await expect.poll(() => unseenOnServer(fx)).toBe(1505);
  await expect(page.getByText('1505 unseen', { exact: true })).toBeVisible();
  expect(fx.library.sim.requests.filter((r) => !r.startsWith('GET')).length - before).toBe(4);
  expect(fx.library.sim.requests.filter((r) => r.startsWith('GET /highlights'))).toEqual([]);
});

test('the first download shows the whole feed, not a part of it', async ({ page, fx }) => {
  addFeedItems(fx.library, 'The Long Pour', 700);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/feed`);
  await expect(page.getByText('705 unseen', { exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: /new item/ })).toHaveCount(0);
});

test('undo pressed twice at once takes back the last two changes in order', async ({ page, fx }) => {
  await openFeed(page, fx);
  const first = rows(page).first();
  const title = (await first.locator('.title').textContent())!;
  await first.getByRole('link').click();
  await expect(page.getByRole('heading', { level: 1, name: title })).toBeVisible();
  await expect.poll(() => unseenOnServer(fx)).toBe(4);
  await page.keyboard.press('u');
  await expect(rows(page)).toHaveCount(5);
  await page.evaluate(() => {
    const press = (key: string, shiftKey = false) => document.body.dispatchEvent(new KeyboardEvent('keydown', { key, shiftKey, bubbles: true, cancelable: true }));
    press('m');
    press('z');
  });
  await expect(page.getByText('Undone.')).toBeVisible();
  await expect.poll(() => unseenOnServer(fx)).toBe(4);
  await expect(first.getByText('Unseen.')).toHaveCount(0);
  await page.keyboard.press('m');
  await expect.poll(() => unseenOnServer(fx)).toBe(5);
  await page.keyboard.press('Shift+M');
  await expect.poll(() => unseenOnServer(fx)).toBe(0);
  await page.evaluate(() => {
    for (let i = 0; i < 2; i++) document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', bubbles: true, cancelable: true }));
  });
  await expect.poll(() => unseenOnServer(fx)).toBe(4);
  await expect(rows(page)).toHaveCount(5);
  await expect(first.getByText('Unseen.')).toHaveCount(0);
});
