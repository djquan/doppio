import type { Page } from '@playwright/test';
import type { Fixture } from './support/fixture.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

const MANY = 400;
const TAG = 'by-the-hundred';

/** One article with hundreds of highlights, all newer than what is there. Every second one has a tag. */
function addMany({ sim, ids }: Fixture['library']) {
  const like = [...sim.highlights.values()].find((h) => h.value.document_id === ids.margins)!.value;
  for (let i = 0; i < MANY; i++) {
    const id = `01900000-0000-7000-8000-3${String(i).padStart(11, '0')}`;
    const value = { ...like, id, quote: `Passage number ${i}.`, note: '', tags: i % 2 ? [] : [TAG], anchor: null, position: i, highlighted_at: Date.now() + i };
    sim.highlights.set(id, { value, rev: ++sim.rev, clocks: {} });
  }
}
const quotes = (page: Page) => page.locator('.wrap .quote');
const passage = (page: Page, i: number) => page.getByRole('link', { name: `Passage number ${i}.`, exact: true });

async function goTo(page: Page, i: number) {
  await expect(async () => {
    await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
    await expect(passage(page, i)).toBeAttached({ timeout: 300 });
  }).toPass();
  await passage(page, i).evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
}

test('the highlights are drawn as far as a person scrolls, in the order of the text', async ({ page, fx }) => {
  addMany(fx.library);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/highlights`);
  await expect(passage(page, 0)).toBeVisible();
  const total = fx.library.sim.highlights.size;
  await expect(page.locator('.head')).toContainText(`${total} highlights`);
  await page.waitForTimeout(500);
  expect(await quotes(page).count()).toBeLessThan(MANY / 2);

  await goTo(page, MANY - 1);
  const shown = await quotes(page).allTextContents();
  expect(shown.filter((q) => q.startsWith('Passage number'))).toEqual(Array.from({ length: MANY }, (_, i) => `Passage number ${i}.`));
  await expect(async () => {
    await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
    await expect(quotes(page)).toHaveCount(total, { timeout: 300 });
  }).toPass();
  await expect(page.locator('.wrap h2')).toHaveCount(new Set([...fx.library.sim.highlights.values()].map((h) => h.value.document_id)).size);
});

for (const tagged of [false, true])
  test(`going back leads to the same place, however far down${tagged ? ', also among the highlights with a tag' : ''}`, async ({ page, fx }) => {
    addMany(fx.library);
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
    await page.goto(`${fx.url}/#/highlights`);
    if (tagged) await page.locator('.filters').getByRole('link', { name: TAG }).click();
    const at = tagged ? 370 : 330;
    await goTo(page, at);
    const y = await page.evaluate(() => scrollY);
    await page.locator('nav, .bar').getByRole('link', { name: /^Inbox/ }).first().click();
    await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
    await page.goBack();
    await expect(passage(page, at)).toBeInViewport();
    expect(Math.abs((await page.evaluate(() => scrollY)) - y)).toBeLessThan(3);
  });

test('beside an article the highlights go on as the list is scrolled, and stay when the article closes', async ({ page, fx, isMobile }) => {
  test.skip(isMobile, 'there is no room beside the article');
  addMany(fx.library);
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/highlights`);
  await passage(page, 1).click();
  await expect(page.locator('[data-pane]')).toBeVisible();
  await expect(async () => {
    await page.locator('[data-pane]').evaluate((pane) => pane.scrollTo(0, pane.scrollHeight));
    await expect(passage(page, 390)).toBeAttached({ timeout: 300 });
  }).toPass();
  await page.goBack();
  await expect(page.locator('[data-pane]')).toHaveCount(0);
  await expect(passage(page, 390)).toBeAttached();
});
