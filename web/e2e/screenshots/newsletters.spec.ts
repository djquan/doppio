import { mkdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from '@playwright/test';
import { MAILBOX, startMailroom, type Mailroom } from '../support/mail.ts';
import { PASSWORD, setupThroughTheUi, signInThroughTheUi } from '../support/test.ts';

/** Every screen a newsletter shows up on, from a real mail server with mails as they are sent. */
const out = resolve(import.meta.dirname, '../../screenshots-review/newsletters');
mkdirSync(out, { recursive: true });

const mails = resolve(import.meta.dirname, '../../../crates/doppio-ingest/tests/fixtures/mails');
const MAILS = ['substack', 'mailchimp', 'beehiiv', 'plain_flowed', 'shift_jis'];

const SIZES = {
  phone: [390, 844, true],
  cover: [344, 882, true],
  open: [884, 1104, true],
  laptop: [1280, 800, false],
} as const;

let room: Mailroom;
test.beforeEach(async ({ page }) => {
  room = await startMailroom();
  for (const name of MAILS) await room.deliverRaw(readFileSync(`${mails}/${name}.eml`, 'utf8'));
  await setupThroughTheUi(page, room);
});
test.afterEach(async () => room.stop());

for (const scheme of ['light', 'dark'] as const) {
  for (const [name, [width, height, touch]] of Object.entries(SIZES)) {
    test(`newsletters ${name} ${scheme}`, async ({ browser }) => {
      const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, hasTouch: touch, isMobile: touch, deviceScaleFactor: 1 });
      const page = await ctx.newPage();
      const shot = async (screen: string) => {
        await page.evaluate(() => document.fonts.ready);
        await page.waitForTimeout(400);
        await page.screenshot({ path: `${out}/${screen}-${name}-${scheme}.png` });
      };
      const settings = () => page.goto(`${room.url}/#/settings/newsletters`);
      const connect = page.getByRole('button', { name: 'Connect', exact: true });

      await signInThroughTheUi(page, room, 'dan', PASSWORD);
      await page.getByRole('heading', { name: 'Inbox' }).waitFor();
      await settings();
      await page.getByLabel('Mail address').fill('ann@gmail.com');
      await shot('1-form-gmail');
      await page.getByLabel('Mail address').fill('ann@hotmail.com');
      await shot('2-form-hotmail');
      await page.getByLabel('Mail address').fill(MAILBOX.username);
      await page.getByLabel('App password').fill('wrong');
      await page.getByLabel('Mail server').fill('localhost');
      await page.getByLabel('Port').fill(String(room.mailPort));
      await connect.click();
      await page.getByRole('alert').waitFor();
      await page.getByRole('alert').scrollIntoViewIfNeeded();
      await shot('3-form-refused');
      await page.getByLabel('App password').fill(MAILBOX.password);
      await connect.click();
      await page.getByText('Connected. Last checked').waitFor();
      await shot('4-connected');

      await page.goto(`${room.url}/#/feed`);
      const items = page.getByRole('list', { name: 'Feed', exact: true }).getByRole('listitem');
      await items.nth(2).waitFor();
      await shot('5-feed');
      if (name !== 'laptop') {
        await page.getByRole('button', { name: 'All feeds' }).click();
        await shot('6-picker');
        await page.keyboard.press('Escape');
      }
      await items.filter({ hasText: 'The bridge that would not' }).getByRole('link').first().click();
      await page.locator('.body p').first().waitFor();
      await shot('7-article');

      await page.goto(`${room.url}/#/settings/feeds`);
      const sender = page.locator('.subs li').filter({ hasText: 'Ines Marlow' });
      await sender.scrollIntoViewIfNeeded();
      await shot('8-feeds');
      await sender.getByRole('button').click();
      await page.getByRole('button', { name: 'Stop showing' }).click();
      await shot('9-editor');
      await page.getByRole('button', { name: /^Stop showing Ines/ }).click();

      await room.setPassword('changed');
      await settings();
      await page.getByRole('button', { name: 'Check now' }).click();
      await page.getByText('The last check did not work').waitFor();
      await shot('10-trouble');
      await room.setPassword(MAILBOX.password);
      await ctx.close();
    });
  }
}
