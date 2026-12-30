import { saveFiles, scan } from './support/files.ts';
import { expect, installApp, setupThroughTheUi, test } from './support/test.ts';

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
