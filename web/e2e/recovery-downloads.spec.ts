import { readFile } from 'node:fs/promises';
import { readRecoveryFile } from '../src/replica/recovery.ts';
import { expect, installApp, setupThroughTheUi, test } from './support/test.ts';

test('a large offline recovery download makes files that can each be imported', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await page.goto(doppio.url + '/#/settings/account');
  await context.setOffline(true);
  const copies = Array.from({ length: 5_001 }, (_, i) => ({
    title: 'Water', quote: 'The river ' + i, note: 'At the bend', color: 'blue', tags: ['route'],
  }));
  for (const batch of [copies.slice(0, 5_000), copies.slice(5_000)]) {
    await page.getByLabel('Recovery file').setInputFiles({
      name: 'passages.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(batch)),
    });
    await page.getByRole('button', { name: 'Keep on this device' }).click();
    await expect(page.getByText(batch.length === 1 ? 'Added 1 local copy.' : 'Added 5000 local copies.')).toBeVisible();
  }

  await page.getByRole('button', { name: 'Download recovered highlights' }).click();
  const parts = [];
  for (const n of [1, 2]) {
    const part = page.getByRole('button', { name: `Download part ${n} of 2` });
    await expect(part).toBeVisible();
    const saved = page.waitForEvent('download');
    await part.click();
    const file = await saved;
    expect(file.suggestedFilename()).toBe(`doppio-recovered-highlights-part-${n}-of-2.json`);
    const result = await readRecoveryFile(new Blob([new Uint8Array(await readFile(await file.path()))]));
    if ('problem' in result) throw new Error(result.problem);
    parts.push(...result.copies);
  }
  expect(parts).toEqual(copies);
  await page.reload();
  await expect(page.getByText(/You have 5001 local copies/)).toBeVisible();
});
