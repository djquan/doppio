import type { Page } from '@playwright/test';
import { MAILBOX, type Mail, type Mailroom } from './support/mail.ts';
import { expect, installApp, setupThroughTheUi, test } from './support/test.ts';

/** The way newsletters are laid out: tables, a preheader, and a footer. */
const letter = (text: string) => `<html><body><div style="display:none">Preheader</div>
<table width="600"><tr><td><table><tr><td><p>${text}</p><p>${'It goes on for a while. '.repeat(20)}</p></td></tr></table></td></tr></table></body></html>`;

const BRIDGES: Mail = { from: 'Spans <spans@example.com>', subject: 'The bridge that moved', html: letter('Engineers watched the deck sway.') };
const KETTLE: Mail = { from: 'Kettle <news@kettle.example>', subject: 'Water first', html: letter('Most of a cup is water.'), hoursAgo: 3 };

async function connect(page: Page, room: Mailroom, password: string = MAILBOX.password) {
  await page.goto(`${room.url}/#/settings/newsletters`);
  await page.getByLabel('Mail address').fill(MAILBOX.username);
  await page.getByLabel('App password').fill(password);
  await page.getByLabel('Mail server').fill('localhost');
  await page.getByLabel('Port').fill(String(room.mailPort));
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
}

const onServer = (page: Page, path: string, rows: string): Promise<number> =>
  page.evaluate(async ([path, rows]) => (await (await fetch(`/api/v1${path}`)).json())[rows!].length, [path, rows]);

const state = (page: Page) => page.locator('.box [role=status]');

test('connect a mailbox, and read, highlight and find a newsletter, also offline', async ({ page, mailroom, context }) => {
  await mailroom.deliver(BRIDGES, KETTLE);
  await setupThroughTheUi(page, mailroom);
  await connect(page, mailroom, 'not-the-password');
  await expect(page.getByRole('alert')).toContainText('app password');
  await page.getByLabel('App password').fill(MAILBOX.password);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(state(page)).toHaveText('Connected. Last checked just now.');
  await expect(page.getByText('Newsletters from 2 senders')).toBeVisible();
  await expect(page.locator('body')).not.toContainText(MAILBOX.password);

  await page.goto(`${mailroom.url}/#/feed`);
  const row = page.getByRole('listitem').filter({ hasText: BRIDGES.subject });
  await expect(row.getByText('Spans', { exact: true })).toBeVisible();
  await row.getByRole('link', { name: BRIDGES.subject }).click();
  await expect(page.locator('.body').getByText('Engineers watched')).toBeVisible();
  await expect(page.locator('.byline').getByRole('link', { name: 'Spans' })).toBeVisible();
  await expect(page.locator('.body table')).toHaveCount(0);
  await expect(page.locator('.body')).not.toContainText('Preheader');

  await installApp(page);
  await context.setOffline(true);
  await page.reload();
  const text = page.locator('.body').getByText('Engineers watched');
  await expect(text).toBeVisible();
  await text.evaluate((el) => getSelection()!.selectAllChildren(el));
  await page.getByRole('button', { name: /yellow/i }).click();
  await context.setOffline(false);
  await expect(page.locator('mark[data-hid]')).toHaveText('Engineers watched the deck sway.');
  await expect.poll(() => onServer(page, '/highlights', 'highlights')).toBe(1);
  await page.goto(`${mailroom.url}/#/search?q=${encodeURIComponent('goes on for a while')}`);
  await expect(page.locator('.hits').getByRole('link', { name: BRIDGES.subject })).toBeVisible();
});

test('stop showing a sender, and show it again', async ({ page, mailroom }) => {
  await mailroom.deliver(BRIDGES, KETTLE);
  await setupThroughTheUi(page, mailroom);
  await connect(page, mailroom);
  await expect(page.getByText('Newsletters from 2 senders')).toBeVisible();

  await page.getByRole('link', { name: 'among your feeds' }).click();
  const sender = page.locator('.subs li').filter({ hasText: 'Kettle' });
  await expect(sender.getByText('news@kettle.example')).toBeVisible();
  await expect(sender.getByText('mail:')).toHaveCount(0);
  await sender.getByRole('button', { name: 'Edit Kettle' }).click();
  await page.getByRole('button', { name: 'Stop showing' }).click();
  await page.getByRole('button', { name: 'Stop showing Kettle' }).click();
  await expect(sender).toHaveCount(0);

  await page.goto(`${mailroom.url}/#/feed`);
  await expect(page.getByRole('link', { name: BRIDGES.subject })).toBeVisible();
  await expect(page.getByRole('link', { name: KETTLE.subject })).toHaveCount(0);

  await page.goto(`${mailroom.url}/#/settings/newsletters`);
  await mailroom.deliver({ ...BRIDGES, subject: 'A second bridge' });
  await page.getByRole('button', { name: 'Check now' }).click();
  await expect.poll(() => onServer(page, '/documents', 'documents')).toBe(2);
  await expect(state(page)).toContainText('Connected.');
  const muted = page.getByRole('list', { name: 'Senders you do not see' });
  await muted.getByRole('button', { name: 'Show Kettle again' }).click();
  await expect(muted).toHaveCount(0);
  await expect(page.getByText('Newsletters from 2 senders')).toBeVisible();
  await page.goto(`${mailroom.url}/#/feed`);
  await expect(page.getByRole('link', { name: KETTLE.subject })).toBeVisible();
  await expect(page.getByRole('link', { name: 'A second bridge' })).toBeVisible();
});

test('change the folder without the password, then disconnect and keep what was read', async ({ page, mailroom }) => {
  await mailroom.deliver(BRIDGES, { ...KETTLE, folder: 'Letters' });
  await setupThroughTheUi(page, mailroom);
  await connect(page, mailroom);
  await expect(page.getByText('Newsletters from 1 sender ')).toBeVisible();
  await page.getByRole('button', { name: 'Change' }).click();
  await page.getByLabel('Folder').fill('Nowhere');
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('no folder');
  await page.getByLabel('Folder').fill('Letters');
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByText('Folder Letters at localhost')).toBeVisible();
  await expect(page.getByText('Newsletters from 2 senders')).toBeVisible();

  await page.getByRole('button', { name: 'Disconnect' }).click();
  await page.getByRole('button', { name: 'Disconnect the mailbox' }).click();
  await expect(page.getByLabel('App password')).toHaveValue('');
  await page.goto(`${mailroom.url}/#/feed`);
  await expect(page.getByRole('link', { name: BRIDGES.subject })).toBeVisible();
  await expect(page.getByRole('link', { name: KETTLE.subject })).toBeVisible();
});

test('the sections of the settings fit on the narrowest screen', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.setViewportSize({ width: 344, height: 882 });
  await page.goto(`${doppio.url}/#/settings/newsletters`);
  const tabs = page.getByRole('navigation', { name: 'Settings sections' });
  await expect(tabs.getByRole('link', { name: 'Reading' })).toBeVisible();
  expect(await tabs.evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  const heights = await tabs.getByRole('link').evaluateAll((all) => all.map((a) => Math.round(a.getBoundingClientRect().height)));
  expect(Math.max(...heights)).toBeLessThan(50);
});

test('the form knows the server of common providers, and says where a password no longer works', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/newsletters`);
  const [address, server] = [page.getByLabel('Mail address'), page.getByLabel('Mail server')];
  await address.fill('ann@gmail.com');
  await expect(server).toHaveValue('imap.gmail.com');
  await address.fill('ann@work.example');
  await expect(server).toHaveValue('');
  await address.fill('dan@me.com');
  await expect(server).toHaveValue('imap.mail.me.com');
  await address.fill('dan@me.community');
  await expect(server).toHaveValue('');
  await server.fill('mail.work.example');
  await address.fill('dan@work.example');
  await expect(server).toHaveValue('mail.work.example');
  await address.fill('ann@gmail.com');
  await expect(page.getByRole('link', { name: 'How to get one from Gmail' })).toBeVisible();
  await address.fill('ann@icloud.com');
  await expect(server).toHaveValue('imap.mail.me.com');
  await server.fill('imap.example.org');
  await expect(server).toHaveValue('imap.example.org');
  await address.fill('ann@hotmail.com');
  await expect(page.getByText('Microsoft does not let other programs sign in')).toBeVisible();
});
