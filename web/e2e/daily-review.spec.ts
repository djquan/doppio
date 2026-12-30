import { join } from 'node:path';
import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, invite, setupAdmin } from './support/api.ts';
import type { Fixture } from './support/fixture.ts';
import { Doppio } from './support/restartable.ts';
import { root } from './support/server.ts';
import { expect, installApp, replicaNames, signInThroughTheUi, test } from './support/test.ts';

/** The oldest highlight of each article, and then the second one of the first article. */
const FIVE = [
  'The screen shows what is here, now, and the network becomes a courier that brings news when it can.',
  'two streams from one basket',
  'A note in the margin sits level with the line that caused it.',
  'An unread count is a debt, and it grows when you look away.',
  'A reader that only works online is a website with a nicer font.',
];

const quote = (page: Page) => page.locator('.wrap blockquote');
const button = (page: Page, name: string) => page.locator('.bar, .after').getByRole('button', { name, exact: true });
const finished = (page: Page) => page.getByRole('heading', { name: 'That was today’s review' });
const reviewed = ({ sim }: Fixture['library']) =>
  [...sim.highlights.values()].map((h) => h.value).filter((h) => h.reviewed_at).sort((a, b) => a.reviewed_at! - b.reviewed_at!).map((h) => h.quote);

async function openReview(page: Page, fx: Fixture) {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/review`);
  await expect(quote(page)).toHaveText(FIVE[0]!);
}

test('five highlights a day come up one by one, and then the day is done', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/highlights`);
  await page.getByRole('link', { name: 'Review 5 today' }).click();
  for (const [i, words] of FIVE.entries()) {
    await expect(quote(page)).toHaveText(words);
    await expect(page.locator('.head')).toContainText(`${i + 1} of 5`);
    expect(reviewed(fx.library)).not.toContain(words);
    await button(page, i < 4 ? 'Next' : 'Finish').click();
  }
  await expect(finished(page)).toBeVisible();
  await expect(page.getByText('You looked at 5 highlights. Others come up tomorrow.')).toBeVisible();
  await expect.poll(() => reviewed(fx.library)).toEqual(FIVE);

  await page.reload();
  await expect(finished(page)).toBeVisible();
  await page.goto(`${fx.url}/#/highlights`);
  await page.getByRole('link', { name: 'Reviewed today' }).click();
  await button(page, 'Review 5 more').click();
  await expect(page.locator('.head')).toContainText('6 of 10');
  expect(FIVE).not.toContain(await quote(page).textContent());
});

test('a person can go back to what they looked at, and on again, without looking twice', async ({ page, fx }) => {
  await openReview(page, fx);
  await expect(button(page, 'Previous')).toBeDisabled();
  await button(page, 'Next').click();
  await expect(quote(page)).toHaveText(FIVE[1]!);
  await expect.poll(() => reviewed(fx.library)).toEqual(FIVE.slice(0, 1));
  const patches = () => fx.library.sim.requests.filter((r) => r.startsWith('PATCH /highlights/')).length;
  await button(page, 'Previous').click();
  await expect(quote(page)).toHaveText(FIVE[0]!);
  await expect(page.locator('.head')).toContainText('1 of 5');
  await button(page, 'Next').click();
  await expect(quote(page)).toHaveText(FIVE[1]!);
  expect(patches()).toBe(1);
});

test('the review works from the keyboard, and the way back from the article leads to the same highlight', async ({ page, fx }) => {
  await openReview(page, fx);
  await page.keyboard.press('j');
  await expect(quote(page)).toHaveText(FIVE[1]!);
  await page.keyboard.press('Space');
  await expect(quote(page)).toHaveText(FIVE[2]!);
  await page.keyboard.press('k');
  await expect(quote(page)).toHaveText(FIVE[1]!);
  await page.keyboard.press('j');
  await expect(quote(page)).toHaveText(FIVE[2]!);
  await page.keyboard.press('Enter');
  await expect(page.locator('.title h1')).toContainText('Marginalia');
  await expect(page).toHaveURL(/#\/read\/.*\?h=/);
  await page.goBack();
  await expect(quote(page)).toHaveText(FIVE[2]!);
  await expect(page.locator('.title h1')).toHaveCount(0);
  await page.keyboard.press('n');
  await expect(page.getByRole('dialog', { name: 'Edit highlight' }).getByLabel('Note')).toBeFocused();
});

test('a highlight is edited in the review, and one that is deleted there makes room for another', async ({ page, fx }) => {
  const { sim } = fx.library;
  await openReview(page, fx);
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  await button(page, 'Edit').click();
  await editor.getByLabel('Note').fill('Still true.');
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(editor).toHaveCount(0);
  await expect(page.locator('.wrap .note')).toHaveText('Still true.');
  await expect.poll(() => [...sim.highlights.values()].find((h) => h.value.quote === FIVE[0])!.value.note).toBe('Still true.');

  await button(page, 'Edit').click();
  await editor.getByRole('button', { name: 'Delete' }).click();
  await expect(editor).toHaveCount(0);
  await expect(quote(page)).not.toHaveText(FIVE[0]!);
  await expect(page.locator('.head')).toContainText('1 of 5');
  await expect.poll(() => [...sim.highlights.values()].some((h) => h.value.quote === FIVE[0])).toBe(false);
  expect(reviewed(fx.library)).toEqual([]);
});

test('a review without a connection is kept and sent later', async ({ page, fx }) => {
  await openReview(page, fx);
  await installApp(page);
  await expect(quote(page)).toHaveText(FIVE[0]!);
  await fx.down();
  for (const words of FIVE.slice(1)) {
    await button(page, 'Next').click();
    await expect(quote(page)).toHaveText(words);
  }
  await page.reload();
  await expect(quote(page)).toHaveText(FIVE[4]!);
  await button(page, 'Finish').click();
  await expect(finished(page)).toBeVisible();
  expect(reviewed(fx.library)).toEqual([]);
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => reviewed(fx.library), { timeout: 20_000 }).toEqual(FIVE);
  await expect(finished(page)).toBeVisible();
});

test('completed reviews survive a restored backup, an app upgrade and a pending note', async ({ page }) => {
  const server = await new Doppio(join(root, 'web/dist')).open();
  try {
    const api = authed(server.url, await setupAdmin(server.url, server.setupToken));
    const doc = uuidv7();
    const at = Date.now() - 60_000;
    await api.put(`/documents/${doc}`, { url: 'https://example.com/review', html: '<p>one, two, three</p>', at });
    for (const [i, quote] of ['one', 'two', 'three'].entries()) {
      await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote, at: at + i });
    }
    await signInThroughTheUi(page, server, 'dan');
    await server.backUp();
    await page.goto(`${server.url}/#/review`);
    await expect(quote(page)).toHaveText('one');
    await button(page, 'Next').click();
    await expect(quote(page)).toHaveText('two');
    await page.getByLabel('Show again').selectOption({ label: 'In 7 days' });
    await button(page, 'Next').click();
    await expect(quote(page)).toHaveText('three');
    const highlights = async (): Promise<{ quote: string; reviewed_at: number | null; review_interval_days?: number; note: string }[]> => (await api.get('/highlights')).highlights;
    const times = async () => (await highlights()).flatMap((h) => h.reviewed_at == null ? [] : [h.reviewed_at]);
    await expect.poll(times).toHaveLength(2);
    const before = await times();
    await button(page, 'Previous').click();
    await expect(quote(page)).toHaveText('two');
    server.connect('refuse');
    await button(page, 'Edit').click();
    const editor = page.getByRole('dialog', { name: 'Edit highlight' });
    await editor.getByLabel('Note').fill('On the train');
    await editor.getByRole('button', { name: 'Done' }).click();
    await expect(page.locator('.wrap .note')).toHaveText('On the train');
    const [name] = await replicaNames(page);
    await page.goto('about:blank');
    await server.restore();
    server.connect('open');
    expect(await times()).toEqual([]);
    await page.goto(`${server.url}/icon.svg`);
    // A library upgrade clears the cursor before the server can report a restore.
    await page.evaluate((name) => new Promise<void>((ok, fail) => {
      const open = indexedDB.open(name!);
      open.onerror = () => fail(open.error);
      open.onsuccess = () => {
        const tx = open.result.transaction('meta', 'readwrite');
        tx.objectStore('meta').put(0, 'cursor');
        tx.oncomplete = () => (open.result.close(), ok());
        tx.onabort = () => fail(tx.error);
      };
    }), name);
    await page.goto(`${server.url}/#/review`);
    await expect.poll(async () => (await highlights()).find((h) => h.quote === 'two')?.note).toBe('On the train');
    await expect.poll(times).toEqual(before);
    expect((await highlights()).find((h) => h.quote === 'two')?.review_interval_days).toBe(7);
    await expect(quote(page)).toHaveText('three');
  } finally {
    await server.close();
  }
});

test('an offline review survives a reload and comes back on the scheduled day on another device', async ({ page, context, browser, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const at = Date.now() - 60_000;
  const doc = uuidv7();
  await api.put(`/documents/${doc}`, { url: 'https://example.com/days', html: '<p>Morning and evening</p>', at });
  for (const [i, words] of ['Morning', 'evening'].entries()) {
    await api.put(`/highlights/${uuidv7()}`, { document_id: doc, quote: words, at: at + i });
  }
  await signInThroughTheUi(page, doppio, 'dan');
  await installApp(page);
  await page.goto(`${doppio.url}/#/review`);
  await expect(quote(page)).toHaveText('Morning');
  await context.setOffline(true);
  await page.getByLabel('Show again').selectOption({ label: 'In 7 days' });
  await button(page, 'Next').click();
  await expect(quote(page)).toHaveText('evening');
  await expect(page.getByLabel('Show again')).toHaveValue('0');
  await page.getByLabel('Show again').selectOption({ label: 'In 30 days' });
  await button(page, 'Finish').click();
  await expect(finished(page)).toBeVisible();
  await page.reload();
  await expect(page.getByText(/Next scheduled review on/)).toBeVisible();
  await context.setOffline(false);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  const marks = async (): Promise<{ quote: string; reviewed_at: number; review_interval_days: number }[]> => (await api.get('/highlights')).highlights;
  await expect.poll(async () => (await marks()).map((m) => m.review_interval_days).sort((a, b) => a - b)).toEqual([7, 30]);

  const other = await browser.newPage();
  try {
    const scheduled = (await marks()).find((m) => m.quote === 'Morning')!;
    const time = new Date(scheduled.reviewed_at);
    time.setDate(time.getDate() + 6);
    time.setHours(12, 0, 0, 0);
    await other.clock.install({ time });
    await signInThroughTheUi(other, doppio, 'dan');
    await other.goto(`${doppio.url}/#/highlights`);
    await other.getByRole('link', { name: /^Review on / }).click();
    await expect(other.getByRole('heading', { name: 'You’re caught up' })).toBeVisible();
    await expect(quote(other)).toHaveCount(0);
    await other.clock.fastForward('24:00:00');
    await expect(quote(other)).toHaveText('Morning');
    await expect(other.locator('.head')).toContainText('1 of 1');
  } finally {
    await other.close();
  }
});

test('in a page that stays open, others come up the next day', async ({ page, fx }) => {
  await page.clock.install();
  await openReview(page, fx);
  for (const words of [...FIVE.slice(1), null]) {
    await button(page, words ? 'Next' : 'Finish').click();
    await page.clock.runFor(1000);
    if (words) await expect(quote(page)).toHaveText(words);
  }
  await expect(finished(page)).toBeVisible();
  await page.clock.fastForward('24:00:00');
  await expect(quote(page)).toBeVisible();
  await expect(page.locator('.head')).toContainText('1 of 5');
  expect(FIVE).not.toContain(await quote(page).textContent());
});

test('without highlights the review says how to begin, and Highlights does not offer one', async ({ page, fx }) => {
  fx.library.sim.highlights.clear();
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/review`);
  await expect(page.getByText('There is nothing to review yet.')).toBeVisible();
  await page.goto(`${fx.url}/#/highlights`);
  await expect(page.getByText('No highlights yet.')).toBeVisible();
  await expect(page.getByRole('link', { name: /^Review/ })).toHaveCount(0);
});

test('finishing the review elsewhere leaves an open note on its original highlight', async ({ page, doppio }) => {
  const api = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  const at = Date.now() - 60_000;
  const doc = uuidv7();
  const words = ['one', 'two', 'three', 'four', 'five', 'six'];
  await api.put(`/documents/${doc}`, { url: 'https://example.com/numbers', html: `<p>${words.join(', ')}</p>`, at });
  const ids = words.map(() => uuidv7());
  for (const [i, id] of ids.entries()) {
    await api.put(`/highlights/${id}`, { document_id: doc, quote: words[i], at: at + i });
  }
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/review`);
  await expect(quote(page)).toHaveText('one');
  await page.keyboard.press('n');
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const note = editor.getByLabel('Note');
  await note.fill('Keep');
  for (const id of ids.slice(1)) {
    const now = Date.now();
    await api.patch(`/highlights/${id}`, { at: now, reviewed_at: now });
  }
  await page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await expect(page.locator('.empty h2')).toHaveText('That was today’s review');
  await expect(note).toBeFocused();
  await expect(note).toHaveValue('Keep');
  await note.press('End');
  await note.pressSequentially(' this');
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(finished(page)).toBeVisible();
  await expect.poll(async () => {
    const all = (await api.get('/highlights')).highlights as { quote: string; note: string }[];
    return all.filter((h) => h.note).map((h) => [h.quote, h.note]);
  }).toEqual([['one', 'Keep this']]);
});

test('a review that began on one device goes on on another, and each person has their own', async ({ browser, doppio }) => {
  const admin = await setupAdmin(doppio.url, doppio.setupToken);
  const guest = await invite(doppio.url, admin, 'guest');
  const mine = authed(doppio.url, admin);
  const theirs = authed(doppio.url, guest);
  const at = Date.now() - 60_000;
  for (const [who, words] of [[mine, ['one', 'two', 'three']], [theirs, ['someone else’s']]] as const) {
    const id = uuidv7();
    await who.put(`/documents/${id}`, { url: 'https://example.com/a', title: 'Numbers', html: `<p>${words.join(', and then ')}</p>`, at });
    for (const [n, q] of words.entries()) await who.put(`/highlights/${uuidv7()}`, { document_id: id, quote: q, at: at + n });
  }

  const [laptop, phone] = [await browser.newPage(), await browser.newPage()];
  for (const page of [laptop, phone]) {
    await signInThroughTheUi(page, doppio, 'dan');
    await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
    await page.goto(`${doppio.url}/#/review`);
    await expect(quote(page)).toHaveText('one');
    await expect(page.locator('.head')).toContainText('1 of 3');
  }
  const known = async () => ((await mine.get('/highlights')).highlights as { reviewed_at: number | null }[]).filter((h) => h.reviewed_at !== null).length;
  /** The app asks for news when a person comes back to it. */
  const look = (page: Page) => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  await button(laptop, 'Next').click();
  await expect(quote(laptop)).toHaveText('two');
  await expect.poll(known).toBe(1);
  await look(phone);
  await expect(quote(phone), 'the phone hears of it').toHaveText('two');
  await expect(phone.locator('.head')).toContainText('2 of 3');
  await button(phone, 'Next').click();
  await expect(quote(phone)).toHaveText('three');
  await expect.poll(known).toBe(2);
  await look(laptop);
  await expect(quote(laptop)).toHaveText('three');

  const times = async (who: typeof mine) => ((await who.get('/highlights')).highlights as { reviewed_at: number | null }[]).map((h) => h.reviewed_at !== null);
  expect(await times(mine)).toEqual([false, true, true]);
  expect(await times(theirs)).toEqual([false]);
});

test.describe('beside an open article', () => {
  test.skip(({ isMobile }) => isMobile, 'one screen at a time');
  test.use({ viewport: { width: 1504, height: 900 } });

  test('the review stays there and the article follows it', async ({ page, fx }) => {
    await openReview(page, fx);
    await page.getByRole('link', { name: 'The case for slow software that works offline' }).click();
    await expect(page.locator('.title h1')).toContainText('slow software');
    await expect(quote(page)).toHaveText(FIVE[0]!);
    await button(page, 'Next').click();
    await expect(quote(page)).toHaveText(FIVE[1]!);
    await page.locator('.wrap .from').click();
    await expect(page.locator('.title h1')).toContainText('double shot');
    await page.goBack();
    await expect(page.locator('.title h1')).toHaveCount(0);
    await expect(quote(page)).toHaveText(FIVE[1]!);
  });
});
