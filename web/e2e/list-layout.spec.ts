import type { Page } from '@playwright/test';
import { expect, signInThroughTheUi, test } from './support/test.ts';

test.skip(({ isMobile }) => isMobile, 'the one-line row is for wide screens');

const box = async (page: Page, selector: string) => (await page.locator(selector).first().boundingBox())!;
const right = (b: { x: number; width: number }) => b.x + b.width;
const ROW = '.list .row';

for (const width of [1280, 1720]) {
  test(`rows reach the right edge like the header, with the date at the end (${width} px)`, async ({ page, fx }) => {
    await page.setViewportSize({ width, height: 800 });
    await signInThroughTheUi(page, fx, 'dan');
    await expect(page.locator(ROW).first()).toBeVisible();
    const row = await box(page, ROW);
    expect(right(row)).toBeCloseTo(right(await box(page, '.head')), 0);
    expect(right(row) - right(await box(page, `${ROW} .when`))).toBeLessThan(24);
    await page.goto(`${fx.url}/#/feed`);
    await expect(page.getByRole('list', { name: 'Feed', exact: true })).toBeVisible();
    expect(right(await box(page, ROW))).toBeCloseTo(right(await box(page, '.head')), 0);
  });
}

test('the actions take the place of the date on hover and on keyboard focus, and nothing moves', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  const row = page.locator(ROW).first();
  const when = row.locator('.when');
  const archive = row.getByRole('button', { name: 'Archive' });
  await expect(when).toHaveCSS('opacity', '1');
  await expect(row.locator('.acts')).toHaveCSS('opacity', '0');
  const before = await box(page, `${ROW} .open`);

  await row.hover();
  await expect(when).toHaveCSS('opacity', '0');
  await expect(row.locator('.acts')).toHaveCSS('opacity', '1');
  const icon = (await row.getByRole('button', { name: 'More actions' }).locator('svg').boundingBox())!;
  expect(Math.abs(right(icon) - right((await when.boundingBox())!))).toBeLessThan(4);
  expect(await box(page, `${ROW} .open`)).toEqual(before);

  await page.reload();
  await expect(when).toHaveCSS('opacity', '1');
  await archive.focus();
  await expect(when).toHaveCSS('opacity', '0');
  await expect(row.locator('.acts')).toHaveCSS('opacity', '1');
});

test('the ellipsis that cuts a line looks like the excerpt, not like the title', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  const line = page.locator(`${ROW}.unseen .open`).first();
  await expect(line).toHaveCSS('text-overflow', 'ellipsis');
  const look = (el: Element) => [getComputedStyle(el).color, getComputedStyle(el).fontWeight];
  expect(await line.evaluate(look)).toEqual(await line.locator('.excerpt').evaluate(look));
  await expect(line.locator('.title')).toHaveCSS('font-weight', '650');
});
