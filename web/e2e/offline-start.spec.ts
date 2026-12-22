import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

const FIRST = 'The case for slow software that works offline';

test.beforeEach(async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await installApp(page);
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
});

test('the library opens at once while the server accepts connections and never answers', async ({ page, fx }) => {
  fx.mode = 'hang';
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible({ timeout: 3000 });
});

test('an article opens from the offline copy after the server stops', async ({ page, fx }) => {
  await expect.poll(() => page.evaluate(async () => {
    const db = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
    return new Promise<number>((ok) => {
      const open = indexedDB.open(db.name!);
      open.onsuccess = () => {
        const n = open.result.transaction('content').objectStore('content').count();
        n.onsuccess = () => (open.result.close(), ok(n.result));
      };
    });
  })).toBeGreaterThan(4);
  await fx.down();
  await page.reload();
  await page.getByRole('link', { name: FIRST }).click();
  await expect(page.getByText('A reader that only works online is a website with a nicer font.').first()).toBeVisible();
  await fx.up();
});

test('a session that ended shows the library with the sign in form over it', async ({ page, context, fx }) => {
  await context.clearCookies();
  await page.reload();
  await expect(page.getByRole('link', { name: FIRST })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Your session ended' })).toBeVisible();
  expect(fx.library.sim.documents.size).toBeGreaterThan(0);
});
