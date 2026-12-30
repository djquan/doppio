import { expect, signInThroughTheUi, test } from './support/test.ts';

test.skip(({ isMobile }) => !isMobile, 'a mouse can select the text instead');

test('a tap anywhere on a highlight opens it, except on its tag and its button', async ({ page, fx, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await signInThroughTheUi(page, fx, 'dan');
  const link = page.locator('nav').getByRole('link', { name: 'Highlights' });
  await link.tap();
  const row = page.locator('.doc li').filter({ hasText: 'And this is the phone version.' });
  await expect(row).toBeVisible();
  const quote = (await row.locator('.quote').textContent())!;

  await row.getByRole('button', { name: 'Copy' }).tap();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toContain(quote);
  await expect(page).toHaveURL(/#\/highlights$/);

  await row.getByRole('link', { name: 'design' }).tap();
  await expect(page).toHaveURL(/#\/highlights\?tag=design$/);

  await expect(page.getByText('1 highlight', { exact: true })).toBeVisible();
  const note = (await row.locator('.note').boundingBox())!;
  await page.touchscreen.tap(note.x + note.width - 10, note.y + note.height / 2);
  await expect(page).toHaveURL(/#\/read\//);
  await expect(page.locator('.body')).toContainText(quote);
});

test('the filters and titles of highlights are as tall as a finger needs', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.goto(`${fx.url}/#/highlights`);
  for (const target of [page.locator('.filters a').first(), page.locator('.doc h2 a').first()]) {
    await expect(target).toBeVisible();
    const reach = await target.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const x = box.x + 20;
      let n = 0;
      for (let y = box.y - 20; y < box.bottom + 20; y++) if (el.contains(document.elementFromPoint(x, y))) n++;
      return n;
    });
    expect(reach).toBeGreaterThanOrEqual(40);
  }
});
