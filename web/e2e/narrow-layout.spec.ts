import { expect, signInThroughTheUi, test } from './support/test.ts';

test.use({ viewport: { width: 390, height: 844 } });

test('a long feed name wraps without squeezing its count or its button', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/settings/feeds`);
  const name = page.getByRole('listitem').filter({ hasText: 'benchnotes' }).getByLabel('Name');
  await name.fill('The Electronic Frontier Foundation and Friends');
  await name.blur();
  await page.goto(`${fx.url}/#/feed`);
  const group = page.getByRole('region', { name: /Electronic Frontier/ });
  const lines = (el: Element) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    return new Set([...range.getClientRects()].map((r) => Math.round(r.top))).size;
  };
  expect(await group.getByRole('button', { name: 'Mark as read' }).evaluate(lines)).toBe(1);
  expect(await group.locator('header .n').evaluate(lines)).toBe(1);
});

test('the outline of the search box is not cut off by the header', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/search`);
  const head = (await page.locator('.head').boundingBox())!;
  const input = (await page.getByRole('searchbox').boundingBox())!;
  expect(input.y - (head.y + head.height)).toBeGreaterThanOrEqual(3);
});
