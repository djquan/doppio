import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { test, type Page } from '@playwright/test';
import { startFixture, type Fixture } from '../support/fixture.ts';
import { addMagazine } from '../support/magazine.ts';
import { signInThroughTheUi } from '../support/test.ts';

/** Every screen at every shape of window. `OUT`, `SIZES`, `SCHEMES` and `SCREENS` narrow it down. */
const out = resolve(import.meta.dirname, '../../screenshots-review', process.env.OUT ?? 'sizes');
mkdirSync(out, { recursive: true });

/** The browser takes some of the height, except in an installed app. The Fold sizes are for the usual display zoom. */
const SIZES = {
  'phone': [390, 760, true],
  'phone-small': [360, 640, true],
  'phone-flat': [844, 390, true],
  'fold8-cover': [440, 640, true],
  'fold8-open': [932, 650, true],
  'fold8-tall': [704, 880, true],
  'fold7-open': [749, 780, true],
  'tablet': [1024, 768, true],
  'window-half': [960, 1000, false],
  'laptop': [1280, 720, false],
  'fw13': [1504, 900, false],
  'desktop': [1920, 1000, false],
  'wide': [2560, 1300, false],
} as const;
type Size = keyof typeof SIZES;

const list = (name: string, all: string[]) => process.env[name]?.split(',') ?? all;
const sizes = list('SIZES', Object.keys(SIZES)) as Size[];
const schemes = list('SCHEMES', ['dark']) as ('light' | 'dark')[];
const wanted = list('SCREENS', []);

let fx: Fixture;
test.beforeEach(async () => {
  fx = await startFixture();
  addMagazine(fx.library);
});
test.afterEach(async () => fx.stop());

async function settle(page: Page) {
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(400);
}

for (const scheme of schemes) {
  for (const name of sizes) {
    test(`${name} ${scheme}`, async ({ browser }) => {
      const [width, height, touch] = SIZES[name];
      const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, hasTouch: touch, isMobile: touch, deviceScaleFactor: 1 });
      const page = await ctx.newPage();
      const shot = async (screen: string) => {
        if (wanted.length && !wanted.includes(screen)) return;
        await settle(page);
        await page.screenshot({ path: `${out}/${screen}-${name}-${scheme}.png` });
      };
      await signInThroughTheUi(page, fx, 'dan');
      await page.getByText('The case for slow software').first().waitFor();
      await shot('inbox');
      await page.goto(`${fx.url}/#/feed`);
      const items = page.getByRole('list', { name: 'Feed', exact: true }).getByRole('listitem');
      await items.first().waitFor();
      await shot('feed');
      await items.nth(4).getByRole('link').click();
      await page.locator('.body p').first().waitFor();
      await shot('article');
      await page.getByRole('button', { name: 'Appearance' }).click();
      await shot('appearance');
      await page.keyboard.press('Escape');
      await page.evaluate(() => scrollTo(0, 900));
      await shot('article-middle');
      await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
      await page.locator('mark[data-hid]').first().waitFor();
      await page.evaluate(() => scrollTo(0, 0));
      await shot('article-highlights');
      await page.locator('mark[data-hid]').first().click();
      await page.getByRole('dialog').waitFor();
      await shot('editor');
      await page.keyboard.press('Escape');
      const all = page.getByRole('button', { name: /highlights$/ });
      if (await all.count()) {
        await all.click();
        await shot('highlight-sheet');
        await page.keyboard.press('Escape');
      }
      await page.locator('.body p').nth(3).evaluate((el) => getSelection()!.selectAllChildren(el));
      await page.waitForTimeout(300);
      await shot('selection');
      await page.goto(`${fx.url}/#/feed`);
      await items.first().waitFor();
      await items.nth(2).hover();
      await items.nth(2).getByRole('button', { name: 'More actions' }).click();
      await shot('row-menu');
      await page.keyboard.press('Escape');
      await page.goto(`${fx.url}/#/highlights`);
      await page.getByText('Name of the app.').waitFor();
      await shot('highlights');
      await page.goto(`${fx.url}/#/search?q=the`);
      await page.locator('.hits li').first().waitFor();
      await shot('search');
      await page.goto(`${fx.url}/#/settings/feeds`);
      await page.getByRole('heading', { name: 'Your feeds' }).waitFor();
      await shot('settings-feeds');
      await page.goto(`${fx.url}/#/settings/reading`);
      await page.getByText('After you move an article').first().waitFor();
      await shot('settings-reading');
      await ctx.close();
    });
  }
}
