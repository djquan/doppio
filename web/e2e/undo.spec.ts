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

test('undo in the message puts an unseen article back as unseen', async ({ page, fx }) => {
  await archive(page, fx);
  await page.getByRole('status').filter({ hasText: 'Archived.' }).getByRole('button', { name: 'Undo' }).click();
  await expect(row(page).getByText('Unseen.')).toBeAttached();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: false });
});

test('Z takes back one change after another, and says when there is nothing left', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  const list = page.getByRole('list', { name: 'Inbox' }).getByRole('listitem');
  await expect(list).toHaveCount(3);
  await page.keyboard.press('j');
  await page.keyboard.press('e');
  await expect(list).toHaveCount(2);
  await page.keyboard.press('l');
  await expect(list).toHaveCount(1);
  await page.keyboard.press('z');
  await expect(list).toHaveCount(2);
  await page.keyboard.press('z');
  await expect(list).toHaveCount(3);
  await expect(list.first()).toContainText(FIRST);
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: false });
  await page.keyboard.press('z');
  await expect(page.getByText('Nothing to undo.')).toBeVisible();
});

test('undo after archiving from the reader keeps an article that was seen as seen', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => onServer(fx).seen).toBe(true);
  await page.getByRole('button', { name: 'Archive', exact: true }).first().click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect.poll(() => onServer(fx).location).toBe('archive');
  await page.getByRole('status').filter({ hasText: 'Archived.' }).getByRole('button', { name: 'Undo' }).click();
  await expect.poll(() => onServer(fx)).toMatchObject({ location: 'inbox', seen: true });
});

test('a seen mark, which is answered without a body, is sent once', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: FIRST }).click();
  await expect.poll(() => onServer(fx).seen).toBe(true);
  await page.waitForTimeout(1500);
  expect(fx.library.sim.requests.filter((r) => r === 'POST /documents/seen')).toHaveLength(1);
});
