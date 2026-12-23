import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

declare global {
  interface Window {
    /** How often the page turned a part of the article into text. */
    texts: number;
  }
}

async function openArticle(page: Page, fx: Fixture) {
  await page.addInitScript(() => {
    window.texts = 0;
    const real = Range.prototype.toString;
    Range.prototype.toString = function (this: Range) {
      window.texts++;
      return real.call(this);
    };
  });
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
  await expect(page.locator('.body mark').first()).toBeVisible();
  await page.waitForLoadState('networkidle');
  await page.evaluate(() => (window.texts = 0));
}
const texts = (page: Page) => page.evaluate(() => window.texts);

test('moving the mouse over the text finds the paragraph without reading the text before it', async ({ page, fx, isMobile }) => {
  test.skip(isMobile, 'there is no mouse');
  await openArticle(page, fx);
  const paragraphs = page.locator('.body p');
  for (const i of [0, 1, 2]) {
    await paragraphs.nth(i).hover();
    await expect(paragraphs.nth(i)).toHaveAttribute('data-focused-block', 'mouse');
  }
  expect(await texts(page)).toBe(0);
});

test('the bar for a selection follows the text while it scrolls, and the text is not read again', async ({ page, fx, isMobile }) => {
  await page.setViewportSize({ width: 800, height: 500 });
  await openArticle(page, fx);
  const paragraph = page.locator('.body p').nth(3);
  await paragraph.evaluate((el) => {
    el.scrollIntoView({ block: 'center' });
    getSelection()!.selectAllChildren(el);
  });
  const bar = page.getByRole('toolbar', { name: 'Highlight the selection' });
  await expect(bar).toBeVisible();
  await page.waitForTimeout(300);
  const gap = async () => (await bar.boundingBox())!.y - (await paragraph.boundingBox())!.y;
  const before = await gap();
  await page.evaluate(() => (window.texts = 0));
  for (let i = 0; i < 5; i++) {
    await page.evaluate(() => scrollBy({ top: 12, behavior: 'instant' }));
    await page.waitForTimeout(50);
  }
  // On a touch screen it is at the bottom, away from the menu of the system.
  if (!isMobile) expect(Math.abs((await gap()) - before)).toBeLessThan(2);
  expect(await texts(page)).toBe(0);
});
