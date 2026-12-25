import type { Page } from '@playwright/test';
import type { ContentState } from '../src/api/types.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import type { Fixture } from './support/fixture.ts';
import { changeDocument } from './support/library.ts';
import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

/** Give a document this state before the app has heard of it, then open it. */
async function open(page: Page, fx: Fixture, title: string, state: ContentState, body: string | null) {
  const { sim, contents } = fx.library;
  const id = [...sim.documents.values()].find((r) => r.value.title === title)!.value.id;
  changeDocument(fx.library, id, { content_state: state, content_id: 7 });
  if (body === null) contents.delete(id);
  else contents.set(id, { content_id: 7, html: body });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${id}`);
  await expect(page.getByRole('heading', { name: title })).toBeVisible();
  return id;
}

const SAVED = 'A short note about short notes';
const FED = 'Water is an ingredient';
const notice = (page: Page) => page.getByTestId('body-notice');

test('an open archived article keeps its old text during an outage and refreshes on reconnection', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const save = (text: string) => api.put(`/documents/${id}`, {
    url: 'https://example.org/train',
    at: Date.now(),
    title: 'The timetable',
    html: `<article><h1>The timetable</h1><p>${text}</p><p>The train follows the estuary from the city to the harbour.</p></article>`,
    replace: true,
  });
  await save('The train leaves at five.');
  await api.patch(`/documents/${id}`, { location: 'archive', seen: true, at: Date.now() });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${id}`);
  const body = page.locator('.body');
  await expect(body).toContainText('The train leaves at five.');

  const path = `**/documents/${id}/content`;
  await page.route(path, (route) => route.abort());
  const failed = page.waitForEvent('requestfailed', (req) => req.url().endsWith(`/documents/${id}/content`));
  await save('The train leaves at six.');
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await failed;
  await expect(body).toContainText('The train leaves at five.');
  await page.unroute(path);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(body).toContainText('The train leaves at six.');
});

test('a saved page that is still pending says it is being fetched', async ({ page, fx }) => {
  await open(page, fx, SAVED, 'pending', null);
  await expect(notice(page)).toHaveText('The page is still being fetched. It will appear here when it is ready.');
});

test('a feed item that is still pending shows and names what the feed sent', async ({ page, fx }) => {
  await open(page, fx, FED, 'pending', '<p>Teaser from the feed.</p>');
  await expect(notice(page)).toHaveText('Showing what the feed sent. The full page is still being fetched.');
  await expect(page.getByText('Teaser from the feed.')).toBeVisible();
});

test('a feed item whose page failed shows what the feed sent and can be tried again', async ({ page, fx }) => {
  const id = await open(page, fx, FED, 'failed', '<p>Teaser from the feed.</p>');
  await expect(notice(page)).toContainText('The page could not be fetched, so this is what the feed sent.');
  await expect(notice(page).getByRole('link', { name: 'Open original' })).toHaveAttribute('href', /longpour/);
  await notice(page).getByRole('button', { name: 'Try again' }).click();
  await expect(notice(page)).toContainText('The full page is still being fetched.');
  expect(fx.library.sim.requests).toContain(`POST /documents/${id}/refetch`);
});

for (const [name, body] of [['no body', null], ['an empty body', '']] as const) {
  test(`a saved page that failed with ${name} says so and does not mention a feed`, async ({ page, fx }) => {
    await open(page, fx, SAVED, 'failed', body);
    await expect(notice(page)).toContainText('The page could not be fetched.');
    await expect(notice(page)).not.toContainText('feed');
    await expect(notice(page)).not.toContainText('device');
    await expect(notice(page).getByRole('link', { name: 'Open original' })).toHaveAttribute('href', 'https://example.com/a-short-one');
    await expect(notice(page).getByRole('button', { name: 'Try again' })).toBeVisible();
  });
}

test('a saved page that failed after an earlier copy says the copy is the earlier one', async ({ page, fx }) => {
  await open(page, fx, SAVED, 'failed', '<p>The earlier copy.</p>');
  await expect(notice(page)).toContainText('The page could not be fetched again, so this is the copy saved earlier.');
});

test('an article that was never downloaded says so offline, and loads when the server is back', async ({ page, fx }) => {
  const { contents } = fx.library;
  const id = [...fx.library.sim.documents.values()].find((r) => r.value.title === SAVED)!.value.id;
  const body = contents.get(id)!;
  contents.delete(id);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: SAVED })).toBeVisible();
  await installApp(page);
  contents.set(id, body);
  await fx.down();
  await page.goto(`${fx.url}/#/read/${id}`);
  await expect(notice(page)).toContainText('This article is not saved on this device.');
  await expect(notice(page).getByRole('button', { name: 'Try again' })).toHaveCount(0);
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.locator('.body').getByText('Brevity is a kindness')).toBeVisible();
  await expect(notice(page)).toHaveCount(0);
});

test('a page saved while offline says it waits for the server', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: SAVED })).toBeVisible();
  await installApp(page);
  await fx.down();
  await page.getByRole('button', { name: 'Save a link' }).click();
  await page.getByPlaceholder('https://').fill('https://example.org/on-a-train');
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: 'https://example.org/on-a-train' }).click();
  await expect(notice(page)).toHaveText('This page has not been fetched yet. That happens when Doppio can reach the server.');
  await fx.up();
});
