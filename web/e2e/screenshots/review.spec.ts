import { mkdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { test, type Page } from '@playwright/test';
import { startFixture, type Fixture } from '../support/fixture.ts';
import { changeDocument } from '../support/library.ts';

const out = resolve(import.meta.dirname, '../../screenshots-review');
mkdirSync(out, { recursive: true });

let fx: Fixture;
let failedSaved: string;
let failedFed: string;
test.beforeAll(async () => {
  fx = await startFixture();
  const fail = (title: string, body: boolean) => {
    const { id } = [...fx.library.sim.documents.values()].find((r) => r.value.title === title)!.value;
    changeDocument(fx.library, id, { content_state: 'failed' });
    if (!body) fx.library.contents.delete(id);
    return id;
  };
  failedSaved = fail('A short note about short notes', false);
  failedFed = fail('Water is an ingredient', true);
});
test.afterAll(async () => fx.stop());

const sizes = [
  { name: '1280', width: 1280, height: 860, touch: false },
  { name: '390', width: 390, height: 844, touch: true },
] as const;

async function settle(page: Page) {
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(500);
}

async function selectText(page: Page, quote: string) {
  await page.evaluate((q) => {
    const body = document.querySelector('.body')!;
    const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const i = n.textContent!.indexOf(q);
      if (i >= 0) {
        const r = document.createRange();
        r.setStart(n, i);
        r.setEnd(n, i + q.length);
        const s = getSelection()!;
        s.removeAllRanges();
        s.addRange(r);
        return;
      }
    }
    throw new Error('no text ' + q);
  }, quote);
}

for (const scheme of ['light', 'dark'] as const) {
  for (const size of sizes) {
    test(`review ${scheme} ${size.name}`, async ({ browser }) => {
      const ctx = await browser.newContext({
        viewport: { width: size.width, height: size.height },
        colorScheme: scheme,
        hasTouch: size.touch,
        isMobile: size.touch,
        deviceScaleFactor: size.touch ? 2 : 1,
      });
      const page = await ctx.newPage();
      const errors: string[] = [];
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('console', (m) => m.type() === 'error' && !/401|404/.test(m.text()) && errors.push(m.text()));
      const shot = async (name: string) => {
        await settle(page);
        await page.screenshot({ path: `${out}/${name}-${scheme}-${size.name}.png` });
      };

      await page.goto(fx.url);
      await page.getByRole('heading', { name: 'Sign in' }).waitFor();
      await shot('login');
      await page.getByLabel('Username').fill('dan');
      await page.getByLabel('Password').fill('correct horse battery staple');
      await page.getByRole('button', { name: 'Sign in' }).click();
      await page.getByRole('heading', { name: 'Inbox' }).waitFor();
      await page.getByText('The case for slow software').waitFor();
      await shot('list');
      if (!size.touch) {
        await page.locator('.list .row').nth(1).hover();
        await shot('list-hover');
      }

      await page.goto(`${fx.url}/#/feed`);
      const items = page.getByRole('list', { name: 'Feed', exact: true }).getByRole('listitem');
      await items.first().waitFor();
      await shot('feed');
      await items.last().getByRole('button', { name: 'More actions' }).click();
      await shot('row-menu');
      await page.keyboard.press('Escape');
      if (size.touch) {
        await page.getByRole('button', { name: 'All feeds' }).click();
        await shot('feed-picker');
        await page.keyboard.press('Escape');
      }
      await items.first().getByRole('link').click();
      await page.locator('.body p').first().waitFor();
      await shot('reader-from-feed');
      await page.evaluate(() => scrollTo(0, document.documentElement.scrollHeight));
      await shot('reader-end');
      await page.goto(`${fx.url}/#/feed?folder=Reading`);
      await page.getByRole('heading', { name: 'Reading' }).waitFor();
      await shot('feed-folder');

      await page.goto(`${fx.url}/#/highlights`);
      await page.getByText('Name of the app.').waitFor();
      await shot('highlights');

      await page.goto(`${fx.url}/#/settings/feeds`);
      await page.getByRole('heading', { name: 'Your feeds' }).waitFor();
      await shot('settings-feeds');
      await page.getByRole('button', { name: 'Edit Bench Notes' }).click();
      await shot('feed-editor');
      await page.keyboard.press('Escape');
      await page.goto(`${fx.url}/#/settings/reading`);
      await page.getByText('After you move an article').first().waitFor();
      await shot('settings-reading');

      await page.goto(`${fx.url}/#/read/${fx.library.ids.margins}`);
      await page.locator('mark[data-hid]').first().waitFor();
      await shot('reader');
      if (size.touch) {
        await page.getByRole('button', { name: /\d+ highlights/ }).click();
        await page.waitForTimeout(400);
        await shot('reader-sheet');
      } else {
        await page.evaluate(() => scrollTo(0, 560));
        await settle(page);
        await shot('reader-margin');
        await selectText(page, 'The margin shows where');
        await page.evaluate(() => getSelection()!.getRangeAt(0).startContainer.parentElement!.scrollIntoView({ block: 'center' }));
        await page.waitForTimeout(500);
        await shot('reader-selection');
      }

      await page.goto(`${fx.url}/#/read/${failedSaved}`);
      await page.getByText('The page could not be fetched.').waitFor();
      await shot('reader-failed');
      await page.goto(`${fx.url}/#/read/${failedFed}`);
      await page.getByText('this is what the feed sent').waitFor();
      await shot('reader-failed-feed');

      await page.goto(`${fx.url}/?title=${encodeURIComponent('How ink is made')}&text=${encodeURIComponent('https://example.org/ink')}#/inbox`);
      await page.getByRole('dialog', { name: 'Save a link' }).waitFor();
      await shot('save-shared');

      if (errors.length) throw new Error(errors.join('\n'));
      await ctx.close();
    });
  }
}
