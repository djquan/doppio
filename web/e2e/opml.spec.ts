import { readFile } from 'node:fs/promises';
import { invite, setupAdmin } from './support/api.ts';
import { startOrigin } from './support/origin.ts';
import { expect, signInThroughTheUi, signOutThroughTheUi, test } from './support/test.ts';

test('oversized feed files stay on the device and a smaller retry exports only this account’s feeds', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  await invite(doppio.url, dan, 'pat');
  await signInThroughTheUi(page, doppio, 'dan');
  const settings = `${doppio.url}/#/settings/feeds`;
  await page.goto(settings);
  const input = page.getByLabel('Import an OPML file');
  const file = { name: 'feeds.opml', mimeType: 'text/x-opml' };
  const uploads: string[] = [];
  page.on('request', (request) => {
    if (request.method() === 'POST' && request.url().endsWith('/api/v1/opml')) uploads.push(request.url());
  });
  await input.setInputFiles({ ...file, buffer: Buffer.alloc(5 * 1024 * 1024 + 1, 32) });
  await expect(page.getByRole('alert')).toContainText('5 MiB');
  await expect(input).toHaveValue('');
  expect(uploads).toHaveLength(0);

  const exportFeeds = async () => {
    const downloading = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Export your feeds' }).click();
    const download = await downloading;
    expect(download.suggestedFilename()).toBe('doppio-feeds.opml');
    return readFile(await download.path(), 'utf8');
  };
  const origin = await startOrigin();
  try {
    const address = `${origin.url}/feed.xml`;
    const xml = `<opml version="2.0"><body><outline text="Private reading"><outline text="Origin" type="rss" xmlUrl="${address}"/></outline></body></opml>`;
    await input.setInputFiles({ ...file, buffer: Buffer.from(xml) });
    await expect(page.getByText('Followed 1 new feed.', { exact: false })).toBeVisible();
    expect(uploads).toHaveLength(1);
    const own = await exportFeeds();
    expect(own).toContain(address);
    expect(own).toContain('Private reading');

    await signOutThroughTheUi(page, doppio.url);
    await signInThroughTheUi(page, doppio, 'pat');
    await page.goto(settings);
    const other = await exportFeeds();
    expect(other).toContain('<opml');
    expect(other).not.toContain(address);
    expect(other).not.toContain('Private reading');
  } finally {
    await origin.stop();
  }
});
