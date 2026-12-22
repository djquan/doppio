import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { startDoppio } from './support/server.ts';
import { expect, installApp, setupThroughTheUi, test } from './support/test.ts';

/** Put a build in place of the running one that differs in its page, as a release does. */
function release(webDir: string, title: string) {
  const edit = (file: string, from: RegExp, to: string) => {
    const path = join(webDir, file);
    const text = readFileSync(path, 'utf8');
    expect(text).toMatch(from);
    writeFileSync(path, text.replace(from, to));
  };
  edit('index.html', /<title>[^<]*<\/title>/, `<title>${title}</title>`);
  edit('sw.js', /(url:"index\.html",revision:")[^"]*/, `$1${title}`);
}

test('an installed app offers an update, and takes it without losing a change that waits', async ({ page, context }) => {
  const webDir = mkdtempSync(join(tmpdir(), 'doppio-web-'));
  cpSync(resolve(import.meta.dirname, '../dist'), webDir, { recursive: true });
  const server = await startDoppio({ webDir });
  try {
    await setupThroughTheUi(page, server);
    await installApp(page);
    const prompt = page.getByText('A new version of Doppio is ready.');

    await context.route('**/api/v1/documents/*', (route) => route.abort());
    await page.getByRole('button', { name: 'Save a link' }).first().click();
    await page.getByPlaceholder('https://').fill('https://example.org/saved-before-the-update');
    await page.getByRole('button', { name: 'Save to inbox' }).click();
    await expect(page.getByText('example.org').first()).toBeVisible();

    release(webDir, 'doppio-next');
    await page.reload();
    await expect(prompt).toBeVisible();
    expect(await page.title(), 'the old version runs until the person agrees').not.toBe('doppio-next');

    await page.getByRole('button', { name: 'Reload' }).click();
    await expect.poll(() => page.title()).toBe('doppio-next');
    await expect(prompt).toHaveCount(0);
    await expect(page.getByText('example.org').first()).toBeVisible();

    await context.unroute('**/api/v1/documents/*');
    await page.evaluate(() => dispatchEvent(new Event('online')));
    await expect
      .poll(async () => (await (await page.request.get(`${server.url}/api/v1/documents`)).json()).documents.length)
      .toBe(1);
  } finally {
    await server.stop();
    rmSync(webDir, { recursive: true, force: true });
  }
});

test('an app that stays open looks for an update by itself', async ({ page }) => {
  const webDir = mkdtempSync(join(tmpdir(), 'doppio-web-'));
  cpSync(resolve(import.meta.dirname, '../dist'), webDir, { recursive: true });
  const server = await startDoppio({ webDir });
  try {
    await page.clock.install();
    await setupThroughTheUi(page, server);
    await page.evaluate(() => navigator.serviceWorker.ready);
    release(webDir, 'doppio-next');
    await page.clock.runFor('01:00:05');
    await expect(page.getByText('A new version of Doppio is ready.')).toBeVisible();
  } finally {
    await server.stop();
    rmSync(webDir, { recursive: true, force: true });
  }
});
