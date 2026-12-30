import { authed, signIn } from './support/api.ts';
import { saveFiles, scan } from './support/files.ts';
import { expect, installApp, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

for (const recovery of ['Retry download', 'reconnect']) test(`a damaged PDF page can recover in place with ${recovery}`, async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, scan(12));
  await installApp(page);
  await page.getByRole('link', { name: /scan/ }).first().click();
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Save all PDF pages offline' }).click();
  const image = page.getByAltText('Page 12, a picture without text');
  const width = () => image.evaluate((img: HTMLImageElement) => img.naturalWidth);
  const url = await image.evaluate((img: HTMLImageElement) => img.src);
  const cached = () => page.evaluate(async (url) => {
    const response = await (await caches.open('doppio-images')).match(url);
    return response ? (await response.blob()).size : 0;
  }, url);
  await expect.poll(cached).toBeGreaterThan(12);
  const length = await cached();
  expect(await width()).toBe(0);
  await context.setOffline(true);
  await page.evaluate(async (url) => {
    const cache = await caches.open('doppio-images');
    const saved = await cache.match(url);
    if (!saved) throw new Error('Page was never downloaded');
    const blob = await saved.blob();
    await cache.put(url, new Response(blob.slice(0, 12, blob.type)));
  }, url);
  await expect.poll(cached).toBe(12);
  const missing = page.getByLabel('Page 12 of 12', { exact: true });
  await missing.scrollIntoViewIfNeeded();
  await expect(missing).toContainText('This page is not saved on this device.');
  const retry = missing.getByRole('button', { name: 'Retry download' });
  await expect(retry).toBeVisible();
  await expect.poll(cached).toBe(0);
  if (recovery === 'Retry download') await retry.click();
  await context.setOffline(false);
  await expect(image).toBeVisible();
  await expect.poll(width).toBe(1600);
  await expect.poll(cached).toBe(length);
  await context.setOffline(true);
  await page.reload();
  await missing.scrollIntoViewIfNeeded();
  await expect.poll(width).toBe(1600);
});

test('a new device keeps the bookmarked scan page and its neighbors near the end of a long file without pinning it', async ({ page, browser, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await saveFiles(page, scan(100));
  await expect(page.getByText('Saved to your inbox.')).toBeVisible();
  const api = authed(doppio.url, await signIn(doppio.url, 'dan'));
  const id = (await api.get('/documents')).documents[0].id;
  await api.patch('/documents/' + id, { location: 'archive', progress: 0.98, at: Date.now() });
  const other = await browser.newPage({ viewport: { width: 425, height: 810 } });
  try {
    await signInThroughTheUi(other, doppio, 'dan');
    await installApp(other);
    const saved = () => other.evaluate(async () => {
      const cache = await caches.open('doppio-images');
      return (await cache.keys()).flatMap((r) => {
        const page = decodeURIComponent(r.url).match(/\/page\/(\d+)\//);
        return page ? [Number(page[1])] : [];
      }).sort((a, b) => a - b);
    });
    await expect.poll(saved, { timeout: 15000 }).toEqual([98, 99, 100]);
    await other.context().setOffline(true);
    await other.goto(doppio.url + '/#/search');
    await other.reload();
    const resume = other.getByRole('region', { name: 'Continue reading' });
    await expect(resume).toContainText('Page 99 of 100');
    await expect(resume).toContainText('Page saved offline');
    await expect(resume).not.toContainText('Pinned offline');
    await resume.getByRole('link', { name: /scan/ }).click();
    await expect(other.getByLabel('Page 99 of 100', { exact: true })).toBeInViewport();
    for (const n of [99, 98, 100]) {
      const image = other.getByAltText(`Page ${n}, a picture without text`);
      await image.scrollIntoViewIfNeeded();
      await expect.poll(() => image.evaluate((el: HTMLImageElement) => el.naturalWidth)).toBe(1600);
    }
    expect(await saved()).toEqual([98, 99, 100]);
    await other.goBack();
    await expect(resume).toBeVisible();
    await other.evaluate(async () => {
      const cache = await caches.open('doppio-images');
      for (const request of await cache.keys()) await cache.delete(request);
    });
    await other.reload();
    await expect(resume).toContainText('Needs connection');
    await expect(resume).not.toContainText('Page saved offline');
    await other.context().setOffline(false);
    await expect(resume).toContainText('Page saved offline', { timeout: 15000 });
    await expect(resume).not.toContainText('Needs connection');
  } finally {
    await other.close();
  }
});
