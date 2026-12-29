import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, installApp, signInThroughTheUi, test } from './support/test.ts';

test('Search offers an unfinished article offline and reopens it at the saved position', async ({ page, doppio, context }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const html = `<article><h1>Along the river</h1>${'<p>The bridge is just around the bend.</p>'.repeat(80)}</article>`;
  await api.put(`/documents/${uuidv7()}`, { url: 'https://example.org/river', title: 'Along the river', html, at: 1 });
  await signInThroughTheUi(page, doppio, owner.username);
  await installApp(page);
  await page.locator('.row a.open').click();
  await expect(page.locator('.body p')).toHaveCount(80);
  await context.setOffline(true);
  const scroll = async (fraction: number) => {
    await page.evaluate(async (part) => {
      await document.fonts.ready;
      scrollTo(0, (document.documentElement.scrollHeight - innerHeight) * part);
    }, fraction);
    await expect.poll(() => page.locator('.meter i').evaluate((bar) => bar.style.width)).toBe(`${fraction * 100}%`);
  };
  await scroll(0.5);
  await page.goto(doppio.url + '/#/search');
  const section = page.getByRole('region', { name: 'Continue reading' });
  const link = section.getByRole('link', { name: /Along the river/ });
  await expect(link).toContainText('50%');
  await page.reload();
  await expect(link).toBeVisible();
  const query = page.getByRole('searchbox');
  await query.fill('bridge');
  await expect(section).toHaveCount(0);
  await expect(page.locator('.hits a')).toContainText('Along the river');
  await query.clear();
  await link.click();
  await expect(page.locator('.body p')).toHaveCount(80);
  await expect.poll(() => page.evaluate(() => scrollY / (document.documentElement.scrollHeight - innerHeight))).toBeCloseTo(0.5, 1);
  await scroll(1);
  await page.goto(doppio.url + '/#/search');
  await expect(page.getByText(/Type a few words/)).toBeVisible();
  await expect(section).toHaveCount(0);
});
