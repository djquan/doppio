import type { Page } from '@playwright/test';
import { invite, setupAdmin } from './support/api.ts';
import { paper, type FileToGive } from './support/files.ts';
import { expect, installApp, PASSWORD, setupThroughTheUi, signInThroughTheUi, signOutThroughTheUi, test } from './support/test.ts';

interface Shared { title?: string; text?: string; url?: string; files?: FileToGive[] }

/** What the system does with a share: it sends the form that the installed manifest describes. */
async function share(page: Page, shared: Shared) {
  const { files = [], ...fields } = shared;
  await Promise.all([
    page.waitForURL((url) => url.pathname === '/' && url.search !== ''),
    page.evaluate(async ({ fields, files }) => {
      const { share_target: target } = await (await fetch('/manifest.webmanifest')).json();
      const form = document.createElement('form');
      Object.assign(form, { action: target.action, method: target.method, enctype: target.enctype, hidden: true });
      const add = (name: string, type: string) => {
        const input = Object.assign(document.createElement('input'), { name, type });
        form.append(input);
        return input;
      };
      for (const [name, value] of Object.entries(fields)) add(target.params[name], 'text').value = value;
      const given = new DataTransfer();
      for (const f of files) given.items.add(new File([Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0))], f.name, { type: f.type }));
      if (files.length) add(target.params.files[0].name, 'file').files = given.files;
      document.body.append(form);
      form.submit();
    }, { fields, files: files.map((f) => ({ name: f.name, type: f.mimeType, data: f.buffer.toString('base64') })) }),
  ]);
}

const dialog = (page: Page) => page.getByRole('dialog', { name: 'Save a link or file' });
const address = (page: Page) => dialog(page).getByLabel('Web address');
const pendingFiles = (page: Page) => page.evaluate(async () => (await caches.keys()).filter((name) => name.startsWith('doppio-shared')));

test('a shared link opens a filled in save, and nothing is saved until the person says so', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  // Android puts the address in `text`, after whatever the other app adds.
  await share(page, { title: 'A shared page', text: 'Look at this: https://example.org/wiki/Ink_(pen).' });
  await expect(address(page)).toHaveValue('https://example.org/wiki/Ink_(pen)');
  await expect(dialog(page)).toContainText('A shared page');
  expect(fx.library.sim.requests.filter((r) => r.startsWith('PUT'))).toEqual([]);

  await dialog(page).getByRole('button', { name: 'Save to inbox' }).click();
  await expect.poll(() => [...fx.library.sim.documents.values()].map((r) => r.value)).toContainEqual(
    expect.objectContaining({ url: 'https://example.org/wiki/Ink_(pen)', title: 'A shared page' }),
  );
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(dialog(page)).toHaveCount(0);
});

test('a link shared while signed out waits through a reload and the sign in', async ({ page, fx }) => {
  await page.goto(fx.url);
  await installApp(page);
  await share(page, { text: 'https://example.org/before-sign-in' });
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await page.reload();
  await page.getByLabel('Username').fill('dan');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(address(page)).toHaveValue('https://example.org/before-sign-in');
});

test('a link shared while offline is kept and sent later', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  await fx.down();
  await share(page, { text: 'https://example.org/on-a-train' });
  await expect(address(page)).toHaveValue('https://example.org/on-a-train');
  await dialog(page).getByRole('button', { name: 'Save for later' }).click();
  await expect(page.getByText('Saved for later.')).toBeVisible();
  await fx.up();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => [...fx.library.sim.documents.values()].map((r) => r.value)).toContainEqual(
    expect.objectContaining({ url: 'https://example.org/on-a-train', location: 'later' }),
  );
});

test('sharing text without an address asks for one', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  await share(page, { text: 'just a thought' });
  await expect(dialog(page).getByRole('alert')).toHaveText('There was no web address in what you shared.');
});

test('a shared file waits through the sign in, is saved, and leaves nothing behind', async ({ page, doppio }) => {
  await setupAdmin(doppio.url, doppio.setupToken);
  await page.goto(doppio.url);
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await installApp(page);
  await share(page, { title: 'paper', files: [paper('Üben & lesen.pdf')] });
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await page.reload();
  await page.getByLabel('Username').fill('dan');
  await page.getByLabel('Password').fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(dialog(page).getByRole('listitem')).toContainText('Üben & lesen.pdf');
  await dialog(page).getByRole('button', { name: 'Save to inbox' }).click();
  await expect(page.getByRole('link', { name: 'Reading Pages in Order' })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(dialog(page)).toHaveCount(0);
  await expect.poll(() => pendingFiles(page)).toEqual([]);
});

test('each tab keeps its own shared files through reloads and cancellations', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  const other = await context.newPage();
  await other.goto(doppio.url);
  await expect(other.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await share(page, { files: [paper('first.pdf')] });
  await expect(dialog(page).getByRole('listitem')).toContainText('first.pdf');
  await share(other, { files: [paper('second.pdf')] });
  await expect(dialog(other).getByRole('listitem')).toContainText('second.pdf');

  await page.reload();
  await expect(dialog(page).getByRole('listitem')).toContainText('first.pdf');
  await dialog(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(page).toHaveURL(/\/#\/inbox$/);
  await other.reload();
  await expect(dialog(other).getByRole('listitem')).toContainText('second.pdf');
  await dialog(other).getByRole('button', { name: 'Cancel' }).click();
  await expect.poll(() => pendingFiles(other)).toEqual([]);
});

test('signing out in another tab keeps a pending file out of the next account', async ({ page, context, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const sam = await invite(doppio.url, dan, 'sam');
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  await share(page, { files: [paper('private.pdf')] });
  await expect(dialog(page).getByRole('listitem')).toContainText('private.pdf');
  const abandoned = await context.newPage();
  await abandoned.goto(doppio.url);
  await share(abandoned, { files: [paper('abandoned.pdf')] });
  await expect(dialog(abandoned).getByRole('listitem')).toContainText('abandoned.pdf');
  await abandoned.close();
  expect(await pendingFiles(page)).toHaveLength(2);

  const other = await context.newPage();
  await signOutThroughTheUi(other, doppio.url);
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
  await signInThroughTheUi(other, doppio, sam.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(dialog(page)).toHaveCount(0);
  expect(new URL(page.url()).search).toBe('');
  await expect.poll(() => pendingFiles(page)).toEqual([]);
});

test('switching accounts after a session expires discards files from closed tabs', async ({ page, context, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const sam = await invite(doppio.url, dan, 'sam');
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await installApp(page);
  await share(page, { files: [paper('private.pdf')] });
  await expect(dialog(page).getByRole('listitem')).toContainText('private.pdf');
  const sharedUrl = page.url();
  const other = await context.newPage();
  await page.close();
  await context.clearCookies();
  await other.goto(doppio.url);
  await expect(other.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
  await other.getByLabel('Username').fill(sam.username);
  await other.getByLabel('Password').fill(sam.password);
  await other.getByRole('button', { name: 'Sign in' }).click();
  await expect(other.getByRole('heading', { name: 'Your session ended' })).toHaveCount(0);
  await expect.poll(() => pendingFiles(other)).toEqual([]);
  await other.goto(sharedUrl);
  await expect(dialog(other).getByRole('alert')).toContainText('did not arrive');
  await expect(dialog(other).getByRole('listitem')).toHaveCount(0);
});

test('a file handed over by an older worker can still be opened and discarded', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.evaluate(async (data) => {
    const cache = await caches.open('doppio-shared');
    await cache.put('/shared/0', new Response(Uint8Array.from(atob(data), (c) => c.charCodeAt(0)), { headers: { 'x-name': 'old%20paper.pdf' } }));
  }, paper().buffer.toString('base64'));
  await page.goto(`${doppio.url}/?files`);
  await expect(dialog(page).getByRole('listitem')).toContainText('old paper.pdf');
  await dialog(page).getByRole('button', { name: 'Cancel' }).click();
  await expect.poll(() => pendingFiles(page)).toEqual([]);
});

test('a new share clears old abandoned files but keeps a share that is still open', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  const [kept, abandoned] = await page.evaluate(async () => {
    const ids = [`1-${crypto.randomUUID()}`, `2-${crypto.randomUUID()}`] as const;
    for (const id of ids) {
      const cache = await caches.open(`doppio-shared-${id}`);
      await cache.put('/shared/0', new Response('%PDF-', { headers: { 'x-name': 'waiting.pdf' } }));
    }
    return ids;
  });
  const other = await context.newPage();
  await other.goto(`${doppio.url}/?files=${kept}`);
  await expect(dialog(other).getByRole('listitem')).toContainText('waiting.pdf');
  await share(page, { files: [paper()] });
  await expect(dialog(page).getByRole('listitem')).toContainText('paper.pdf');
  expect(await pendingFiles(page)).not.toContain(`doppio-shared-${abandoned}`);
  await other.reload();
  await expect(dialog(other).getByRole('listitem')).toContainText('waiting.pdf');
});

test('an address shared the way an older install does it still opens the dialog', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/?text=${encodeURIComponent('https://example.org/older')}`);
  await expect(address(page)).toHaveValue('https://example.org/older');
});

test.describe('without a service worker', () => {
  test.use({ serviceWorkers: 'block' });
  test('a share says that it did not arrive, once', async ({ page, doppio }) => {
    await setupThroughTheUi(page, doppio);
    await share(page, { text: 'https://example.org/lost' });
    await expect(dialog(page).getByRole('alert')).toHaveText('What you shared did not arrive. Share it once more, or add it here.');
    await dialog(page).getByRole('button', { name: 'Cancel' }).click();
    await expect(page).toHaveURL(/\/#\/inbox$/);
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
    await expect(dialog(page)).toHaveCount(0);
  });
});
