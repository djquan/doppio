import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';
const onServer = (fx: Fixture) => fx.library.sim.documents.get(fx.library.ids.first)!.value;
const row = (page: Page) => page.getByRole('listitem').filter({ hasText: FIRST });

async function archive(page: Page, fx: Fixture) {
  await signInThroughTheUi(page, fx, 'dan');
  await row(page).hover();
  await row(page).getByRole('button', { name: 'Archive' }).click();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'archive', seen: true });
}

test('undo in the message puts an unread article back as unread', async ({ page, fx }) => {
  await archive(page, fx);
  await page.getByRole('status').filter({ hasText: 'Archived.' }).getByRole('button', { name: 'Undo' }).click();
  await expect(row(page).getByText('Unread.')).toBeAttached();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: false });
});

test('undo in the row puts an unread article back as unread', async ({ page, fx }) => {
  await archive(page, fx);
  await page.getByRole('list', { name: 'Inbox' }).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: false });
});

test('undo after archiving from the reader keeps an article that was read as read', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => onServer(fx).seen).toBe(true);
  await page.getByRole('button', { name: 'Archive', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect.poll(() => onServer(fx).location).toBe('archive');
  await page.getByRole('status').filter({ hasText: 'Archived.' }).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: true });
});

test('a read mark, which is answered without a body, is sent once', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => onServer(fx).seen).toBe(true);
  await page.waitForTimeout(1500);
  expect(fx.library.sim.requests.filter((r) => r === 'POST /documents/seen')).toHaveLength(1);
});
