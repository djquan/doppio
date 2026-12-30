import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, type Page } from '@playwright/test';
import { launchOptions } from '../playwright.config.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { paper, saveFiles } from './support/files.ts';
import { bodiesStored, expect, installApp, setupThroughTheUi, signInThroughTheUi, test as base } from './support/test.ts';

interface Device {
  first: Page;
  restartFull(): Promise<{ page: Page; freeSpace(): Promise<void> }>;
}

const test = base.extend<{ device: Device }>({
  device: async ({ doppio, isMobile }, use) => {
    const dir = mkdtempSync(join(tmpdir(), 'doppio-quota-'));
    const launch = () => chromium.launchPersistentContext(dir, {
      ...launchOptions, isMobile, hasTouch: isMobile, viewport: { width: isMobile ? 390 : 1280, height: 844 },
    });
    const errors: string[] = [];
    let context = await launch();
    try {
      const first = context.pages()[0]!;
      const origin = doppio.url;
      await use({
        first,
        async restartFull() {
          // Chrome caches a write allowance for an open library. Apply the quota before reopening it.
          await context.close();
          context = await launch();
          const page = context.pages()[0]!;
          page.on('pageerror', (error) => errors.push(error.name));
          const session = await context.newCDPSession(page);
          await session.send('Storage.overrideQuotaForOrigin', { origin, quotaSize: 512 });
          return {
            page,
            async freeSpace() {
              await session.send('Storage.overrideQuotaForOrigin', { origin });
            },
          };
        },
      });
      expect(errors).toEqual([]);
    } finally {
      await context.close();
      rmSync(dir, { recursive: true, force: true });
    }
  },
});

test('a full library reports paused sync and receives the missing article once space returns', async ({ doppio, device }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const save = (title: string) => {
    const id = uuidv7();
    return api.put('/documents/' + id, { at: 1, url: 'https://example.org/' + id, html: '<article><p>On a clear day.</p></article>', title });
  };
  await save('On this device');
  await signInThroughTheUi(device.first, doppio, user.username);
  await installApp(device.first);
  await expect(device.first.getByRole('link', { name: 'On this device' })).toBeVisible();
  const { page, freeSpace } = await device.restartFull();
  await save('Added on the phone');
  await page.goto(doppio.url);
  const warning = page.getByText('Free up space on this device to resume sync.');
  await expect(warning).toBeVisible();
  await expect(page.getByRole('link', { name: 'On this device' })).toBeVisible();
  const added = page.getByRole('link', { name: 'Added on the phone' });
  const show = page.getByRole('button', { name: '1 new item. Show' });
  await expect(added).toHaveCount(0);
  await expect(show).toHaveCount(0);
  await freeSpace();
  await expect(show).toBeVisible({ timeout: 15_000 });
  await expect(warning).toHaveCount(0);
  await show.click();
  await expect(added).toBeVisible();
});

test('a full device warns about an unsaved passage and retries it on leaving after space returns', async ({ doppio, device }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  const path = '/documents/' + id;
  const html = '<article>' + '<p>Above the town the path turned east.</p>'.repeat(100) + '</article>';
  await api.put(path, { at: 1, url: 'https://example.org/walk', html });
  await api.patch(path, { at: 2, seen: true });
  await signInThroughTheUi(device.first, doppio, user.username);
  await installApp(device.first);
  await expect.poll(() => bodiesStored(device.first, id)).toBe(1);
  const { page, freeSpace } = await device.restartFull();
  await page.context().setOffline(true);
  await page.goto(doppio.url + '/#/read/' + id);
  await expect(page.locator('.body p')).toHaveCount(100);
  await page.evaluate(async () => {
    await document.fonts.ready;
    scrollTo(0, (document.documentElement.scrollHeight - innerHeight) / 2);
  });
  await expect(page.getByText(/There is no room left on this device/)).toBeVisible();
  expect((await api.get(path)).progress).toBe(0);
  await freeSpace();
  await page.goto(doppio.url + '/#/search');
  await expect(page.getByRole('region', { name: 'Continue reading' })).toContainText('50%');
  await page.context().setOffline(false);
  await expect.poll(async () => (await api.get(path)).reading_position?.offset ?? 0).toBeGreaterThan(0);
});

test('a full device can read a new article and recover a note on a saved one', async ({ doppio, device }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const saved = uuidv7();
  const archived = uuidv7();
  for (const id of [saved, archived]) {
    const text = id === saved ? 'The path by the sea.' : 'The path across the hill.';
    await api.put('/documents/' + id, { at: 1, url: 'https://example.org/' + id, html: '<article><p>' + text + '</p></article>' });
    await api.patch('/documents/' + id, { at: 2, seen: true, location: id === saved ? 'inbox' : 'archive' });
  }
  await api.put('/highlights/' + uuidv7(), { document_id: saved, quote: 'by the sea', note: 'before', at: 3 });
  const serverNote = async () => (await api.get('/highlights')).highlights[0].note;
  const first = device.first;
  await signInThroughTheUi(first, doppio, user.username);
  await installApp(first);
  await expect.poll(() => bodiesStored(first, saved)).toBe(1);
  expect(await bodiesStored(first, archived)).toBe(0);

  const { page, freeSpace } = await device.restartFull();
  await page.goto(doppio.url + '/#/read/' + archived);
  await expect(page.locator('.body')).toContainText('The path across the hill.');
  await expect(page.getByTestId('body-notice')).toContainText('not saved for offline reading');
  expect(await bodiesStored(page, archived)).toBe(0);

  await page.context().setOffline(true);
  await page.goto(doppio.url + '/#/read/' + saved);
  await page.locator('mark[data-hid]').first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const note = editor.getByRole('textbox', { name: 'Note' });
  await note.fill('keep this note');
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(editor.getByRole('alert')).toContainText('There is no room left on this device');
  await expect(note).toHaveValue('keep this note');
  expect(await serverNote()).toBe('before');
  await freeSpace();
  await page.reload();
  await expect(page.locator('mark[data-hid]').first()).toBeVisible();
  await page.context().setOffline(false);
  await expect.poll(serverNote).toBe('keep this note');
});

test('a full device can read the printed pages of a PDF without replacing its saved text', async ({ doppio, device }) => {
  await setupThroughTheUi(device.first, doppio);
  await installApp(device.first);
  await saveFiles(device.first, paper());
  const open = (page: Page) => page.getByRole('link', { name: 'Reading Pages in Order' }).first().click();
  await open(device.first);
  await expect(device.first.locator('.prose')).toContainText('A page is made for the eye.');
  const { page } = await device.restartFull();
  await page.goto(doppio.url);
  await open(page);
  const toggle = page.getByRole('button', { name: 'Original pages' });
  await toggle.click();
  const picture = page.getByLabel('Page 1 of 2').locator('img');
  await expect.poll(() => picture.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(1600);
  await expect(page.getByTestId('body-notice')).toContainText('not saved for offline reading');
  await page.context().setOffline(true);
  await toggle.click();
  await page.reload();
  await expect(page.locator('.prose')).toContainText('A page is made for the eye.');
  await expect(page.getByTestId('body-notice')).toHaveCount(0);
});
