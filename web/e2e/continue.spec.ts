import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi, test } from './support/test.ts';

test('related reading opens a downloaded article offline and Back returns to the original', async ({ page, doppio, context }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const titles = ['River mouth', 'Coastal walks', 'Further upstream', 'Distant hills', 'Archived crossing'];
  for (const [i, title] of titles.entries()) {
    const html = `<article><h1>${title}</h1>${`<p>${title} with the local walking club in May.</p>`.repeat(24)}</article>`;
    await api.put(`/documents/${uuidv7()}`, {
      title, html, url: `https://${i === 2 ? 0 : i}.example.test/walk/${i}`, at: i + 1,
      location: i === 4 ? 'archive' : 'inbox', tags: [0, 1, 4].includes(i) ? ['coast'] : [],
    });
  }
  await signInThroughTheUi(page, doppio, owner.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(4);
  await context.setOffline(true);
  await page.getByRole('link', { name: /River mouth/ }).click();
  const more = page.locator('.reader').getByRole('button', { name: 'More actions' });
  const openRelated = async () => {
    await more.click();
    await page.getByRole('button', { name: 'Related articles' }).click();
  };
  const related = page.getByRole('dialog', { name: 'Related articles' });
  await openRelated();
  await expect(related.getByRole('link')).toHaveCount(2);
  await expect(related.getByRole('link').first()).toContainText('coast');
  await expect(related.getByRole('link').last()).toContainText('Further upstream');
  await page.keyboard.press('Escape');
  await expect(more).toBeFocused();
  await openRelated();
  await related.getByRole('link', { name: /Coastal walks/ }).click();
  await expect(page.locator('.body')).toContainText('Coastal walks with the local walking club');
  await page.goBack();
  await expect(page.locator('.body')).toContainText('River mouth with the local walking club');
  await expect(related).toHaveCount(0);

  // Both hash changes can arrive after the address has already returned to the original.
  const original = page.url();
  await openRelated();
  const followed = await related.getByRole('link').first().evaluate((link: HTMLAnchorElement) => {
    const from = location.hash;
    link.click();
    const visited = location.hash;
    location.hash = from;
    return visited === link.hash && visited !== from;
  });
  expect(followed).toBe(true);
  await expect(page).toHaveURL(original);
  await expect(related).toHaveCount(0);
  await more.click();
  await expect(page.getByRole('button', { name: 'Related articles' })).toBeVisible();
});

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
