import { expect, signInThroughTheUi, test } from './support/test.ts';

test.use({ viewport: { width: 390, height: 844 } });

test('a feed with a long name keeps its buttons on the screen', async ({ page, fx }) => {
  const sub = [...fx.library.sim.subscriptions.values()].find((s) => s.value.title === 'Bench Notes')!;
  sub.value = { ...sub.value, title: 'The Electronic Frontier Foundation and Friends' };
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/feed/${sub.value.id}`);
  await expect(page.getByRole('heading', { name: /Electronic Frontier/ })).toBeVisible();
  for (const name of ['Edit feed', 'Mark all as seen', 'Save a link']) {
    const box = (await page.locator('.head').getByRole('button', { name }).boundingBox())!;
    expect(box.x, name).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width, name).toBeLessThanOrEqual(390);
    expect(box.height, name).toBeLessThan(60);
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(390);
});

test('the outline of the search box is not cut off by the header', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/search`);
  await expect(page.getByRole('searchbox')).toBeVisible();
  const head = (await page.locator('.head').boundingBox())!;
  const input = (await page.getByRole('searchbox').boundingBox())!;
  expect(input.y - (head.y + head.height)).toBeGreaterThanOrEqual(3);
});

test('each reading choice is one row on the narrowest phone', async ({ page, fx }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/settings/reading`);
  for (const name of ['Theme', 'Text size', 'Line length']) {
    const choices = page.getByRole('radiogroup', { name });
    await choices.scrollIntoViewIfNeeded();
    const tops = await choices.getByRole('radio').evaluateAll((all) => all.map((radio) => radio.closest('label')!).map((el) => [el.getBoundingClientRect().top, el.scrollWidth - el.clientWidth]));
    expect(tops.length, name).toBeGreaterThan(2);
    expect(tops, name).toEqual(tops.map(() => [tops[0]![0], 0]));
  }
});

for (const width of [320, 390]) {
  test(`the two ways to save a link are side by side (${width} px)`, async ({ page, fx }) => {
    await page.setViewportSize({ width, height: 700 });
    await signInThroughTheUi(page, fx, 'dan');
    await page.getByRole('button', { name: 'Save a link' }).first().click();
    const dialog = page.getByRole('dialog', { name: 'Save a link' });
    const at = async (name: string) => {
      const button = dialog.getByRole('button', { name });
      expect(await button.evaluate((el) => el.scrollWidth - el.clientWidth), name).toBe(0);
      return (await button.boundingBox())!;
    };
    const [later, inbox, cancel] = [await at('Save for later'), await at('Save to inbox'), await at('Cancel')];
    expect(later.y).toBe(inbox.y);
    expect(later.width).toBeCloseTo(inbox.width, 0);
    expect(later.height).toBeLessThan(60);
    expect(cancel.y).toBeGreaterThan(later.y + later.height);
  });
}
