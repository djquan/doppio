import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

test('a server that goes quiet does not keep the articles on this device from being found', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.locator('main li').first()).toBeVisible();
  await page.goto(`${fx.url}/#/search`);
  await expect(page.getByRole('searchbox')).toBeVisible();
  fx.mode = 'hang';
  await page.getByRole('searchbox').fill('basket');
  await expect(page.getByText('Type a few words.')).toBeHidden();
  await expect(page.getByRole('status').filter({ hasText: 'The server has not answered yet.' })).toBeVisible({ timeout: 4000 });
  await expect(page.locator('.hits li').first()).toContainText('One basket, two spouts');

  await page.getByRole('searchbox').fill('zzzz');
  await expect(page.getByText('Nothing matches zzzz.')).toBeVisible({ timeout: 4000 });

  // Words that were not looked for yet are not said to be missing.
  await page.evaluate(() => {
    const w = window as unknown as { said: string[] };
    w.said = [];
    new MutationObserver(() => w.said.push(document.querySelector('.empty')?.textContent ?? '')).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await page.getByRole('searchbox').fill('basket');
  await expect(page.locator('.hits li').first()).toContainText('One basket, two spouts', { timeout: 4000 });
  await expect(page.locator('.hits')).toHaveAttribute('aria-busy', 'false');
  expect(await page.evaluate(() => (window as unknown as { said: string[] }).said.filter((t) => t.includes('Nothing matches basket')))).toEqual([]);
});

test('a late answer takes the place of what this device found', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const save = (name: string, title: string, last: string) =>
    authed(doppio.url, dan).put(`/documents/${uuidv7()}`, {
      url: `https://coffee.example.net/${name}`,
      at: Date.now(),
      html: `<html><head><title>${title}</title></head><body><article><h1>${title}</h1>${'<p>The water runs through the grounds and into the cup below, a little at a time.</p>'.repeat(20)}<p>${last}</p></article></body></html>`,
    });
  await save('basket', 'What a basket does', 'That is all.');
  await save('deep', 'What the water does', 'Basket after basket, the basket fills. '.repeat(20));
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.locator('main li')).toHaveCount(2);
  await page.goto(`${doppio.url}/#/search`);
  let answer = () => {};
  const held = new Promise<void>((ok) => (answer = ok));
  await page.route('**/api/v1/search?*', async (route) => {
    await held;
    await route.continue();
  });
  await page.getByRole('searchbox').fill('basket');
  const waiting = page.getByText('The server has not answered yet.');
  const hits = page.locator('.hits li');
  await expect(waiting).toBeVisible({ timeout: 4000 });
  await expect(hits).toHaveText([/What a basket does/]);
  await hits.getByRole('link').focus();
  answer();
  await expect(waiting).toBeHidden();
  await expect(hits).toHaveCount(2);
  await expect(hits.filter({ hasText: 'What a basket does' }).getByRole('link')).toBeFocused();
  await expect(page.getByText('You are offline')).toBeHidden();
});
