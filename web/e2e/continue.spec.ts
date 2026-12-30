import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, outboxCount, signInThroughTheUi, test } from './support/test.ts';

test('another device downloads the last passage and opens it offline at a different line width', async ({ browser, page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const path = `/documents/${uuidv7()}`;
  const paragraphs = Array.from({ length: 90 }, (_, i) =>
    `<p>Stage ${i} 🏔️ <i>along the ridge</i>. ${'The track crossed the valley between two farms. '.repeat(i < 40 ? 1 : 6)}</p>`);
  await api.put(path, { url: 'https://example.org/ridge', title: 'The ridge walk', html: `<article>${paragraphs.join('')}</article>`, at: 1 });
  await signInThroughTheUi(page, doppio, owner.username);
  await page.locator('.row a.open').click();
  const marker = page.locator('.body p').filter({ hasText: 'Stage 42 ' });
  const [begin, end] = await marker.evaluate(async (p) => {
    await document.fonts.ready;
    // The first scroll can reach the reader before the new font's ResizeObserver callback.
    const body = p.closest<HTMLElement>('.body')!;
    body.style.fontSize = '25px';
    const text = body.textContent!;
    const start = text.indexOf(p.textContent!);
    scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 12);
    return [start, start + p.textContent!.length] as const;
  });
  await expect.poll(async () => (await api.get(path)).reading_position?.offset ?? -1).toBeGreaterThanOrEqual(begin);
  const saved = await api.get(path);
  expect(saved.reading_position.offset).toBeLessThan(end);
  expect(saved.reading_position.content_id).toBe(saved.content_id);
  const follow = page.getByRole('button', { name: 'Go to updated bookmark' });
  await expect(follow).toHaveCount(0);
  await page.context().setOffline(true);
  await api.patch(path, { location: 'archive', at: Date.now() });
  const width = page.viewportSize()!.width < 600 ? 1440 : 360;
  const context = await browser.newContext({ viewport: { width, height: 720 } });
  try {
    const other = await context.newPage();
    await signInThroughTheUi(other, doppio, owner.username);
    await installApp(other);
    await expect.poll(() => bodiesStored(other)).toBe(1);
    await context.setOffline(true);
    await other.goto(doppio.url + '/#/search');
    await other.reload();
    const resume = other.getByRole('region', { name: 'Continue reading' });
    await resume.getByRole('link', { name: /The ridge walk/ }).click();
    const passage = other.locator('.body p').filter({ hasText: 'Stage 42 ' });
    await expect.poll(() => passage.evaluate(async (p) => {
      await document.fonts.ready;
      return Math.abs(p.getBoundingClientRect().top - innerHeight / 3);
    })).toBeLessThan(80);
    await other.goto(doppio.url + '/#/search');
    await expect(resume).toBeVisible();
    expect(await outboxCount(other), 'opening the article alone must leave the passage untouched').toBe(0);
    await resume.getByRole('link', { name: /The ridge walk/ }).click();
    await expect(passage).toBeInViewport();
    await expect(other.getByRole('button', { name: 'Go to updated bookmark' })).toHaveCount(0);
    await other.locator('.body p').filter({ hasText: 'Stage 21 ' }).evaluate((p) => {
      scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 12);
    });
    await expect.poll(() => outboxCount(other)).toBe(1);
    await other.goto(doppio.url + '/#/search');
    await expect(resume).toBeVisible();
    await context.setOffline(false);
    await expect.poll(() => outboxCount(other)).toBe(0);
    const reread = await api.get(path);
    expect(reread.progress).toBe(saved.progress);
    expect(reread.reading_position.offset).toBeLessThan(begin);

    // The first reader is still open. A bookmark from elsewhere must not move the words under it.
    await page.context().setOffline(false);
    await page.bringToFront();
    await expect(follow).toBeVisible();
    await expect(marker).toBeInViewport();
    await page.context().setOffline(true);
    await follow.click();
    const earlier = page.locator('.body p').filter({ hasText: 'Stage 21 ' });
    await expect(earlier).toBeInViewport();
    await expect(follow).toHaveCount(0);
    await page.goto(doppio.url + '/#/search');
    await expect(page.getByRole('region', { name: 'Continue reading' })).toBeVisible();
    expect(await outboxCount(page), 'following a bookmark is not new reading').toBe(0);
  } finally {
    await context.close();
  }
});

test('a reset on another device between two offline passages starts a new reading', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const path = '/documents/' + uuidv7();
  const html = '<article>' + '<p>The path turns right before the bridge. Look for the old oak.</p>'.repeat(120) + '</article>';
  await api.put(path, { url: 'https://example.org/path', title: 'The oak', html, at: 1 });
  await api.patch(path, { seen: true, at: 2 });
  await signInThroughTheUi(page, doppio, owner.username);
  await installApp(page);
  await page.locator('.row a.open').click();
  const lines = page.locator('.body p');
  const read = (index: number) => lines.nth(index).evaluate(async (p) => {
    await document.fonts.ready;
    scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 12);
  });
  await expect(lines.last()).toBeAttached();
  await page.context().setOffline(true);
  await read(90);
  await expect.poll(() => outboxCount(page)).toBe(1);
  await api.patch(path, { progress: 0, at: Date.now() });
  await read(30);
  await expect(lines.nth(30)).toBeInViewport();
  await page.goto(doppio.url + '/#/search');
  await expect(page.getByRole('region', { name: 'Continue reading' })).toBeVisible();
  await page.context().setOffline(false);
  await expect.poll(() => outboxCount(page)).toBe(0);
  const current = await api.get(path);
  expect(current.reading_position.offset).toBeGreaterThan(1500);
  expect(current.reading_position.offset).toBeLessThan(2000);
  expect(current.progress).toBeGreaterThan(0.2);
  expect(current.progress).toBeLessThan(0.4);
});

test('an early passage on another device opens offline even below one percent', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const path = '/documents/' + uuidv7();
  const line = 'From the lower slopes, the trail follows the river to the pass. '.repeat(3);
  const html = '<article>' + ('<p>' + line + '</p>').repeat(40) +
    '<p>The old observatory</p>' + ('<p>' + line + '</p>').repeat(50) + '</article>';
  await api.put(path, { url: 'https://example.org/slopes', title: 'A long climb', html, at: 1 });
  const { content_id } = await api.get(path);
  await api.patch(path, {
    at: Date.now(), location: 'archive', seen: true, progress: 0.003, reading_position: { content_id, offset: 40 * line.trim().length },
  });
  await signInThroughTheUi(page, doppio, owner.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await page.context().setOffline(true);
  await page.goto(doppio.url + '/#/search');
  await page.reload();
  const resume = page.getByRole('region', { name: 'Continue reading' });
  await expect(resume).toContainText('<1% read');
  await resume.getByRole('link', { name: /A long climb/ }).click();
  await expect(page.getByText('The old observatory', { exact: true })).toBeInViewport();
  await page.goto(doppio.url + '/#/search');
  await expect(resume).toBeVisible();
  expect(await outboxCount(page)).toBe(0);
});

test('dismissing a bookmark update keeps the current passage and a later update can still be followed', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const path = '/documents/' + uuidv7();
  const html = '<article>' + Array.from({ length: 100 }, (_, i) =>
    `<p>Bridge ${i} 🌉 ${'Steps descend to the south bank. '.repeat(4)}</p>`).join('') + '</article>';
  await api.put(path, { url: 'https://example.org/river', title: 'The river walk', html, at: 1 });
  await signInThroughTheUi(page, doppio, owner.username);
  await page.locator('.row a.open').click();
  const body = page.locator('.body');
  await expect(body).toContainText('Bridge 99');
  await page.evaluate(() => document.fonts.ready);
  const { content_id } = await api.get(path);
  const follow = page.getByRole('button', { name: 'Go to updated bookmark' });
  const start = body.locator('p').first();
  const update = async (stage: number) => {
    await page.context().setOffline(true);
    const offset = await body.evaluate((p, n) => p.textContent!.indexOf(`Bridge ${n} 🌉`), stage);
    expect(offset).toBeGreaterThan(0);
    await api.patch(path, { at: Date.now(), progress: 0.8, reading_position: { content_id, offset } });
    await page.context().setOffline(false);
    await expect(follow).toBeVisible();
    await expect(start).toBeInViewport();
  };
  await update(80);
  await page.getByRole('button', { name: 'Dismiss bookmark update' }).click();
  await expect(follow).toHaveCount(0);
  await expect(start).toBeInViewport();
  await update(32);
  await follow.click();
  await expect(body.locator('p').nth(32)).toBeInViewport();
  await expect(follow).toHaveCount(0);
  const earlier = body.locator('p').nth(14);
  await earlier.evaluate((p) => scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 8));
  const end = await body.evaluate((p) => p.textContent!.indexOf('Bridge 15 🌉'));
  await expect.poll(async () => (await api.get(path)).reading_position?.offset ?? Infinity).toBeLessThan(end);
  await expect(earlier).toBeInViewport();
  await expect(follow).toHaveCount(0);
  expect((await api.get(path)).progress).toBe(0.8);
});

test('two offline screens keep the furthest percentage and open at the later bookmark after reconnecting', async ({ browser, page, doppio }, info) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const id = uuidv7();
  const path = '/documents/' + id;
  const html = '<article>' + Array.from({ length: 100 }, (_, i) =>
    `<p>Turn ${i} 🧭 ${'A long walk through the hills. '.repeat(10)}</p>`).join('') + '</article>';
  await api.put(path, { url: 'https://example.org/turn', title: 'The trail', html, at: 1 });
  await api.patch(path, { seen: true, at: 2 });
  const other = await browser.newPage({ viewport: { width: info.project.name === 'phone' ? 1280 : 375, height: 720 } });
  try {
    for (const [tab, turn] of [[page, 80], [other, 30]] as const) {
      await signInThroughTheUi(tab, doppio, owner.username);
      await installApp(tab);
      await expect.poll(() => bodiesStored(tab, id)).toBe(1);
      await tab.context().setOffline(true);
      await tab.goto(doppio.url + '/#/read/' + id);
      await tab.locator('.body p').filter({ hasText: `Turn ${turn} ` }).evaluate(async (p) => {
        await document.fonts.ready;
        scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 12);
      });
      await expect.poll(() => outboxCount(tab, 'patchDocument')).toBe(1);
      await tab.goto(doppio.url + '/#/search');
      await expect(tab.getByRole('region', { name: 'Continue reading' })).toBeVisible();
    }
    const [first, last] = info.project.name === 'phone' ? [page, other] as const : [other, page] as const;
    for (const tab of [first, last]) {
      await tab.context().setOffline(false);
      await expect.poll(() => outboxCount(tab)).toBe(0);
    }
    const saved = await api.get(path);
    expect(saved.progress).toBeGreaterThan(0.75);
    await last.context().setOffline(true);
    await last.reload();
    await last.getByRole('region', { name: 'Continue reading' }).getByRole('link').click();
    await expect(last.locator('.body p').filter({ hasText: 'Turn 30 ' })).toBeInViewport();
    expect(await outboxCount(last)).toBe(0);
  } finally {
    await other.close();
  }
});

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
