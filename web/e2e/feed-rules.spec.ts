import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { startOrigin, type Origin } from './support/origin.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

let origin: Origin;
test.beforeAll(async () => void (origin = await startOrigin()));
test.afterAll(async () => origin.stop());

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });

async function openRules(page: Page, url: string) {
  await page.goto(url + '/#/settings/feeds');
  await expect(button(page, 'Manage rules')).toBeVisible();
  await button(page, 'Manage rules').click();
  await expect(button(page, 'Add rule')).toBeVisible();
}

test('a feed rule survives a failed save and sorts the first matching article when a new feed arrives', async ({ page, doppio, context }) => {
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  await signInThroughTheUi(page, doppio, account.username);
  await openRules(page, doppio.url);
  await button(page, 'Add rule').click();
  const save = button(page, 'Save rule');
  await expect(save).toBeDisabled();
  await page.getByLabel('Title or excerpt contains').fill('Origin article');
  await expect(save).toBeDisabled();
  await page.getByLabel('Move to').selectOption('later');
  await page.getByLabel('Add tag', { exact: true }).fill('Morning');
  await context.setOffline(true);
  await save.click();
  await expect(page.getByText(/Reconnect to save your rules/)).toBeVisible();
  await expect(page.getByLabel('Add tag', { exact: true })).toHaveValue('Morning');
  await context.setOffline(false);
  await save.click();
  await expect(button(page, 'Edit rule 1')).toBeVisible();
  await page.getByLabel('Site or feed address').fill(origin.url);
  await button(page, 'Find feeds').click();
  await button(page, 'Follow').click();
  await expect.poll(() => api.get('/documents?location=later')).toMatchObject({
    documents: [{ title: 'Origin article', tags: ['Morning'], seen: false }],
  });
  await page.goto(doppio.url + '/#/later');
  await expect(page.getByRole('link', { name: /Origin article/ })).toBeVisible();
});

test('another device changing a rule keeps the pending edit separate until the reader chooses to save', async ({ page, doppio }) => {
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  const id = uuidv7();
  await api.put('/subscriptions/' + id, { feed_url: origin.url + '/feed.xml' });
  await signInThroughTheUi(page, doppio, account.username);
  await openRules(page, doppio.url);
  await button(page, 'Add rule').click();
  await page.getByLabel('Match feed').selectOption(id);
  await page.getByLabel('Mark as seen').check();
  await api.put('/feed-rules', { rules: [{ author: 'Maya', mark_seen: true }] });
  await button(page, 'Save rule').click();
  await expect(page.getByText(/changed on another device/)).toBeVisible();
  await button(page, 'Reload rules').click();
  await expect(page.getByLabel('Match feed')).toHaveValue(id);
  await expect(page.getByLabel('Mark as seen')).toBeChecked();
  await button(page, 'Save rule').click();
  await expect(button(page, 'Edit rule 2')).toBeVisible();
  await button(page, 'Move rule 2 up').click();
  await expect.poll(() => api.get('/feed-rules')).toMatchObject({ rules: [{ subscription_id: id, mark_seen: true }, { author: 'Maya' }] });
  await button(page, 'Edit rule 1').click();
  await page.getByLabel('Move to').selectOption('inbox');
  await page.getByLabel('Mark as seen').uncheck();
  await button(page, 'Save rule').click();
  await expect.poll(() => api.get('/feed-rules')).toMatchObject({ rules: [{ location: 'inbox', mark_seen: false }, { author: 'Maya' }] });
  await page.reload();
  await openRules(page, doppio.url);
  await button(page, 'Remove rule 1').click();
  await button(page, 'Confirm removal').click();
  await expect.poll(() => api.get('/feed-rules')).toMatchObject({ rules: [{ author: 'Maya' }] });
  await expect.poll(() => api.get('/documents?location=feed')).toMatchObject({ documents: [{ title: 'Origin article', seen: false }] });
});

test('reloading after a conflicting edit never overwrites the rule now in that position', async ({ page, doppio }) => {
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  const initial = await api.put('/feed-rules', { rules: [{ phrase: 'Trains', mark_seen: true }] });
  await signInThroughTheUi(page, doppio, account.username);
  await openRules(page, doppio.url);
  await button(page, 'Edit rule 1').click();
  await page.getByLabel('Add tag', { exact: true }).fill('Rail');
  const updated = await api.put('/feed-rules', { version: initial.version, rules: [{ author: 'Maya', mark_seen: true }] });
  await button(page, 'Save rule').click();
  await button(page, 'Reload rules').click();
  await expect(page.getByText(/save your edit as a new rule/)).toBeVisible();
  await expect(page.getByLabel('Title or excerpt contains')).toHaveValue('Trains');
  await expect(page.getByLabel('Add tag', { exact: true })).toHaveValue('Rail');
  expect(await api.get('/feed-rules')).toEqual(updated);
  await button(page, 'Save rule').click();
  await expect.poll(() => api.get('/feed-rules')).toMatchObject({
    rules: [{ author: 'Maya' }, { phrase: 'Trains', tag: 'Rail', mark_seen: true }],
  });
});
