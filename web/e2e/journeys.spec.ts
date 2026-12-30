import { startOrigin, type Origin } from './support/origin.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

let origin: Origin;
test.beforeAll(async () => void (origin = await startOrigin()));
test.afterAll(async () => origin.stop());

test('save a page, read it offline, highlight it, and the highlight survives a reload', async ({ page, doppio, context }) => {
  await setupThroughTheUi(page, doppio);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(`${origin.url}/post`);
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: /Origin article/ }).click();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
  await installApp(page);

  await context.setOffline(true);
  await page.reload();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
  await context.setOffline(false);

  await page.evaluate(() => {
    const p = document.querySelector('.body p')!;
    const r = document.createRange();
    r.setStart(p.firstChild!, 4);
    r.setEnd(p.firstChild!, 19);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(r);
  });
  await page.getByRole('button', { name: /yellow/i }).click();
  await expect(page.locator('mark[data-hid]')).toHaveText('quick brown fox');
  await page.reload();
  await expect(page.locator('mark[data-hid]')).toHaveText('quick brown fox');
});

for (const repair of ['Retry images', 'reconnect']) test(`a broken article image recovers in place on ${repair}`, async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  const path = `/coast-${id}.png`;
  const html = `<article><p>Looking across the bay.</p><img src="${origin.url}${path}" alt="Coast"><p>Low tide at sunset.</p></article>`;
  if (repair === 'reconnect') origin.publishImage(path);
  await api.put(`/documents/${id}`, { url: `${origin.url}/bay`, title: 'Evening coast', location: 'later', html, at: 1 });
  await signInThroughTheUi(page, doppio, user.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  const body = page.locator('.body');
  const photo = body.getByAltText('Coast');
  const width = () => photo.evaluate((img: HTMLImageElement) => img.naturalWidth);
  const retry = page.getByRole('button', { name: 'Retry images' });
  const size = () => page.evaluate(async () => {
    const cache = await caches.open('doppio-images');
    const [key] = await cache.keys();
    const saved = key && await cache.match(key);
    return saved ? (await saved.blob()).size : 0;
  });
  if (repair === 'reconnect') {
    // Damage the automatic download before the browser has decoded the image.
    await expect.poll(size).toBeGreaterThan(12);
    await context.setOffline(true);
    await page.evaluate(async () => {
      const cache = await caches.open('doppio-images');
      const [url] = await cache.keys();
      const original = url && await cache.match(url);
      if (!original) throw new Error('The image is missing');
      const blob = await original.blob();
      await cache.put(url, new Response(blob.slice(0, 12, blob.type)));
    });
    await expect.poll(size).toBe(12);
  }
  await page.goto(doppio.url + '/#/read/' + id);
  await expect(body).toContainText('Low tide at sunset.');
  const text = await body.textContent();
  await expect(retry).toBeVisible();
  expect(await width()).toBe(0);
  await expect.poll(size).toBe(0);
  expect(await body.textContent()).toBe(text);
  if (repair === 'reconnect') await context.setOffline(false);
  else {
    origin.publishImage(path);
    await retry.click();
  }
  await expect.poll(width).toBe(180);
  await expect(retry).toHaveCount(0);
  expect(await body.textContent()).toBe(text);
  await expect.poll(size).toBeGreaterThan(12);
  await context.setOffline(true);
  await page.reload();
  await expect.poll(width).toBe(180);
  await expect(retry).toHaveCount(0);
});

test('a pinned article distinguishes missing images from saved text and retries just the download', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  const title = 'Harbor paintings';
  const path = `/harbor-${id}.png`;
  const html = `<article><p>Boats in the harbor in the early morning.</p><img src="${origin.url}${path}" alt="Boats"></article>`;
  await api.put(`/documents/${id}`, { url: `${origin.url}/paintings`, title, html, at: 1 });
  await signInThroughTheUi(page, doppio, user.username);
  await installApp(page);
  await page.getByRole('link', { name: new RegExp(title) }).click();
  const image = page.locator('.body img').first();
  await expect(image).toBeAttached();
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Pin text offline' }).click();
  await expect(page.getByText('Text pinned on this device.').first()).toBeVisible();
  await page.goto(doppio.url + '/#/settings/reading');
  await expect(page.getByText('Text saved. 0 of 1 image saved')).toBeVisible();
  const retry = page.getByRole('button', { name: 'Retry download of Harbor paintings' });
  await retry.click();
  await expect(page.getByText(/Some images are still missing/)).toBeVisible();
  origin.publishImage(path);
  await retry.click();
  await expect(page.getByText('Text and images saved', { exact: true })).toBeVisible();
  await context.setOffline(true);
  await page.goto(doppio.url + '/#/read/' + id);
  await page.reload();
  await expect.poll(() => image.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(180);
});

test('pinning an archived article offline downloads it on reconnect and keeps it through a reload', async ({ page, doppio, context }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const title = 'Crossing the harbor';
  const html = `<article><h1>${title}</h1>${'<p>Seven fishing boats waited for high tide.</p>'.repeat(12)}</article>`;
  await api.put(`/documents/${id}`, { url: `${origin.url}/harbor`, title, html, location: 'archive', at: 1 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.goto(`${doppio.url}/#/archive`);
  const link = page.getByRole('link', { name: new RegExp(title) });
  await expect(link).toBeVisible();
  await installApp(page);
  await expect(link).toBeVisible();
  expect(await bodiesStored(page)).toBe(0);
  await context.setOffline(true);
  await link.click();
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Pin text offline' }).click();
  await expect(page.getByText('Pinned. Text will download when available.').first()).toBeVisible();
  await page.goto(`${doppio.url}/#/settings/reading`);
  await page.reload();
  await expect(page.getByText('Waiting for text')).toBeVisible();
  await context.setOffline(false);
  await expect(page.getByText('Text saved', { exact: true })).toBeVisible();
  await expect(page.getByText(/This site uses about/)).toBeVisible();
  await context.setOffline(true);
  await page.reload();
  await page.getByRole('link', { name: title, exact: true }).click();
  await expect(page.locator('.body')).toContainText('Seven fishing boats');
  await page.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Remove offline pin' }).click();
  await expect(page.getByText('Offline pin removed.').first()).toBeVisible();
  await page.goto(`${doppio.url}/#/settings/reading`);
  await expect(page.getByText(/1 article is stored now/)).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Pinned on this device' })).toHaveCount(0);
  expect((await api.get(`/documents/${id}`)).location).toBe('archive');
});

test('a saved article has its highlights in place when focus moves to the title', async ({ page, doppio, context }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const quotes = ['The first station', 'The last station'];
  const html = `<article><h1>The journey</h1><p>${quotes[0]}</p>${'<p>The train rolls on.</p>'.repeat(220)}<p>${quotes[1]}</p></article>`;
  await api.put(`/documents/${id}`, { url: `${origin.url}/journey`, html, at: 1 });
  for (const quote of quotes) await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote, at: 2 });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await context.setOffline(true);
  const atFocus = await page.locator('.row a.open').evaluate(
    (link: HTMLAnchorElement) => new Promise<string[]>((resolve) => {
      document.addEventListener('focusin', (event) => {
        if (event.target instanceof HTMLHeadingElement) {
          resolve(Array.from(document.querySelectorAll('.body mark[data-hid]'), (mark) => mark.textContent));
        }
      });
      link.click();
    }),
  );
  expect(atFocus).toEqual(quotes);
  await page.keyboard.press('ArrowDown');
  await expect(page.locator('.body [data-focused-block]')).toBeFocused();
});

test('the reading meter follows a change in window height without another scroll', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const html = `<article><h1>Along the river</h1>${'<p>The bridge is just around the bend.</p>'.repeat(60)}</article>`;
  await api.put(`/documents/${uuidv7()}`, { url: `${origin.url}/meter`, html, at: 1 });
  await page.setViewportSize({ width: 900, height: 620 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').click();
  await expect(page.locator('.body p')).toHaveCount(60);
  const meter = page.locator('.meter i');
  const height = await page.evaluate(async () => {
    await document.fonts.ready;
    const height = document.documentElement.scrollHeight;
    scrollTo(0, (height - innerHeight) / 2);
    return height;
  });
  await expect.poll(() => meter.evaluate((bar) => bar.style.width)).toBe('50%');
  const toolbar = page.getByRole('toolbar', { name: 'Article' });
  if (await toolbar.count()) {
    await expect(toolbar).not.toBeInViewport();
    expect(await page.evaluate(() => document.documentElement.scrollHeight)).toBe(height);
  }
  await page.setViewportSize({ width: 900, height: 1020 });
  const expected = await page.evaluate(() => Math.round(100 * scrollY / (document.documentElement.scrollHeight - innerHeight)));
  expect(expected).toBeGreaterThan(50);
  await expect.poll(() => meter.evaluate((bar) => bar.style.width)).toBe(`${expected}%`);
});

test('an emoji at either edge of the surrounding text cannot stop a highlight from syncing', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const quote = 'The bridge is open';
  const prefix = 'a'.repeat(30) + ' ';
  const suffix = ' ' + 'b'.repeat(30);
  await api.put(`/documents/${id}`, {
    url: `${origin.url}/bridge`,
    html: `<article><p>🚲${prefix}${quote}${suffix}🚲</p></article>`,
    at: 1,
  });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${id}`);
  await page.locator('.body p').first().evaluate((p, quote) => {
    const start = p.textContent.indexOf(quote);
    getSelection()!.setBaseAndExtent(p.firstChild!, start, p.firstChild!, start + quote.length);
  }, quote);
  await page.getByRole('button', { name: /yellow/i }).click();
  await expect.poll(async () => (await api.get('/highlights')).highlights).toMatchObject([{ quote, anchor: { prefix, suffix } }]);
  await page.reload();
  await expect(page.locator('mark[data-hid]')).toHaveText(quote);
});

test('a lost reply and a second device edit leave each note on screen once', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const path = `/highlights/${uuidv7()}`;
  const quote = 'A quiet morning';
  await api.put(`/documents/${id}`, { url: `${origin.url}/morning`, html: `<article><p>${quote}</p></article>`, at: 1 });
  await api.put(path, { document_id: id, quote, note: 'first', at: 2 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').click();
  const mark = page.locator('mark[data-hid]');
  await mark.click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const note = editor.getByRole('textbox', { name: 'Note' });
  await note.fill('on the phone');

  const endpoint = `${doppio.url}/api/v1${path}`;
  await page.route(endpoint, async (route) => {
    const saved = await route.fetch();
    expect(saved.ok()).toBe(true);
    await api.patch(path, { note: 'on the laptop', note_was: 'first', at: Date.now() });
    await route.abort('connectionreset');
  }, { times: 1 });
  const replay = page.waitForResponse((response) => response.url() === endpoint && response.request().method() === 'PATCH');
  await editor.getByRole('button', { name: 'Done' }).click();
  expect((await replay).ok()).toBe(true);
  const expected = 'on the phone\n\non the laptop';
  await expect.poll(async () => (await api.get('/highlights')).highlights).toMatchObject([{ quote, note: expected }]);
  await page.reload();
  await mark.click();
  await expect(note).toHaveValue(expected);
});

test('changing a feed folder leaves another device’s rename intact', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const id = uuidv7();
  const path = `/subscriptions/${id}`;
  await api.put(path, { feed_url: `${origin.url}/feed.xml`, title: 'Original' });
  await signInThroughTheUi(page, doppio, owner.username);
  await page.goto(`${doppio.url}/#/feed/${id}`);
  await page.getByRole('button', { name: 'Edit feed' }).click();
  const editor = page.getByRole('dialog');
  await editor.getByLabel('Folder').fill('Reading');
  await api.patch(path, { title: 'Renamed elsewhere' });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.getByRole('dialog', { name: 'Edit Renamed elsewhere' })).toBeVisible();
  await expect(editor.getByLabel('Folder')).toHaveValue('Reading');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  const current = async () => (await api.get('/subscriptions'))[0];
  await expect.poll(current).toMatchObject({ folder: 'Reading' });
  expect(await current()).toMatchObject({ title: 'Renamed elsewhere', folder: 'Reading' });

  await page.goto(`${doppio.url}/#/settings/feeds`);
  await page.getByRole('button', { name: 'Edit Renamed elsewhere' }).click();
  await editor.getByLabel('Name').fill('Edited here');
  await api.patch(path, { folder: 'New folder' });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(editor.getByLabel('Folder')).toHaveValue('New folder');
  await expect(editor.getByLabel('Name')).toHaveValue('Edited here');
  await editor.getByRole('button', { name: 'Save', exact: true }).click();
  await expect.poll(current).toMatchObject({ title: 'Edited here', folder: 'New folder' });
});

test('the feed link keeps keyboard focus while an open article syncs', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  await api.put(`/subscriptions/${uuidv7()}`, { feed_url: `${origin.url}/feed.xml` });
  await signInThroughTheUi(page, doppio, owner.username);
  await page.goto(`${doppio.url}/#/feed`);
  await page.getByRole('link', { name: 'Origin article' }).click();
  const link = page.locator('.byline').getByRole('link', { name: 'Origin feed' });
  await link.focus();
  const { documents } = await api.get('/documents');
  await api.patch(`/documents/${documents[0].id}`, { tags: ['new tag'], at: Date.now() });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(page.locator('.byline').getByText('new tag')).toBeVisible();
  await expect(link).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Origin feed' })).toBeVisible();
});

test('find a feed from a site address, follow it, and read its item', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.goto(`${doppio.url}/#/settings/feeds`);
  await page.getByLabel('Site or feed address').fill(origin.url);
  await page.getByRole('button', { name: 'Find feeds' }).click();
  await page.getByRole('button', { name: 'Follow' }).click();
  await page.goto(`${doppio.url}/#/feed`);
  await expect(page.getByText('Origin article')).toBeVisible();
  await expect(page.getByRole('listitem').filter({ hasText: 'Origin article' }).getByText('Origin feed')).toBeVisible();
  await page.getByRole('link', { name: 'Origin article' }).click();
  await page.locator('.byline').getByRole('link', { name: 'Origin feed' }).click();
  await expect(page.getByRole('heading', { name: 'Origin feed' })).toBeVisible();

  const unseen = () => page.evaluate(async () => (await (await fetch('/api/v1/documents?seen=false')).json()).documents.length);
  await expect.poll(unseen).toBe(0);
  await page.getByRole('link', { name: 'Seen', exact: true }).click();
  await page.getByRole('button', { name: 'Mark as unseen' }).click();
  await expect.poll(unseen).toBe(1);
  await page.getByRole('link', { name: 'Unseen', exact: true }).click();
  await page.getByRole('button', { name: 'Mark all as seen' }).click();
  await expect.poll(unseen).toBe(0);
  await page.keyboard.press('z');
  await expect(page.getByRole('link', { name: 'Origin article' })).toBeVisible();
  await expect.poll(unseen).toBe(1);
});

test('nested paragraphs of a saved page have space between them', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  await page.getByPlaceholder('https://').fill(`${origin.url}/nested`);
  await page.getByRole('button', { name: 'Save to inbox' }).click();
  await page.getByRole('link', { name: /Nested article/ }).click();
  const [first, second] = [page.locator('.body').getByText('First paragraph'), page.locator('.body').getByText('Second paragraph')];
  await expect(second).toBeVisible();
  expect(await second.evaluate((el) => el.parentElement!.matches('.prose'))).toBe(false);
  const [a, b] = [(await first.boundingBox())!, (await second.boundingBox())!];
  expect(b.y - (a.y + a.height)).toBeGreaterThan(10);
});

test('the installed app opens after the server stops', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await expect(page.getByText('Nothing in your inbox')).toBeVisible();
  await doppio.stop();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(page.getByText('Nothing in your inbox')).toBeVisible();
});

test('an article seeded through the API is read from the offline copy after the server stops', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  await authed(doppio.url, dan).put(`/documents/${uuidv7()}`, { url: `${origin.url}/post`, at: Date.now() });
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.getByRole('link', { name: /Origin article/ })).toBeVisible();
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await doppio.stop();
  await page.reload();
  await page.getByRole('link', { name: /Origin article/ }).click();
  await expect(page.locator('.body').getByText('The quick brown fox')).toBeVisible();
});

test('More on a phone opens the other places, and a tap beside it closes it', async ({ page, fx, isMobile }) => {
  test.skip(!isMobile, 'the tab bar is for phones');
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  const more = page.getByRole('button', { name: 'More', exact: true });
  const menu = page.getByRole('dialog', { name: 'More places' });
  await more.click();
  await expect(menu).toBeVisible();
  await page.mouse.click(100, 100);
  await expect(menu).toHaveCount(0);
  await expect(more).toBeFocused();
  await more.click();
  await menu.getByRole('link', { name: 'Archive' }).click();
  await expect(page.getByRole('heading', { name: 'Archive' })).toBeVisible();
  await expect(menu).toHaveCount(0);
  await expect(more).toHaveAttribute('aria-current', 'page');
});

test('the installed app keeps its license and font notices available offline', async ({ page, context, doppio }) => {
  await setupThroughTheUi(page, doppio);
  await installApp(page);
  await context.setOffline(true);
  for (const [file, text] of [
    ['LICENSE.txt', 'MIT License'],
    ['Literata-OFL.txt', 'The Literata Project Authors'],
    ['SchibstedGrotesk-OFL.txt', 'The Schibsted-Grotesk Project Authors'],
  ] as const) {
    await page.goto(new URL(`/licenses/${file}`, page.url()).href);
    await expect(page.locator('body')).toContainText(text);
  }
});

async function savedHighlight(doppio: { url: string; setupToken: string }) {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const quote = 'A freight train passed the station just before the first light of the morning.';
  await api.put(`/documents/${id}`, { url: `${origin.url}/rail`, html: `<article><h1>The train</h1><p>${quote}</p><p>By the time the train left, the station was full of people on their way to work.</p></article>`, at: 1 });
  await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote, at: 2 });
  return { dan, id, api };
}

test('a long quote missing from the article leaves the other highlights readable', async ({ page, doppio }) => {
  const { dan, id, api } = await savedHighlight(doppio);
  const quote = 'a '.repeat(9999) + 'b';
  const saved = await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote, at: 3 });
  expect(saved.anchor ?? null).toBeNull();
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${id}`);
  await expect(page.locator('mark[data-hid]')).toContainText('A freight train passed');
  expect((await api.get('/highlights')).highlights).toHaveLength(2);
});

test('a margin note stays beside its passage when a scrolled reader grows wider', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const id = uuidv7();
  const quote = 'The bridge was closed overnight.';
  const lines = '<p>We arrived early on the first train. The signal in front of the window turned green just as the doors were about to close.</p>'.repeat(20);
  await api.put(`/documents/${id}`, { url: `${origin.url}/pier`, html: `<article><h1>The bridge</h1>${lines}<p>${quote}</p>${lines}</article>`, at: 1 });
  await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote, note: 'Is there a second crossing?', at: 2 });
  await page.setViewportSize({ width: 900, height: 760 });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${id}`);
  const mark = page.locator('.body mark');
  await expect(mark).toHaveText(quote);
  await page.evaluate(() => document.fonts.ready.then(() => true));
  await mark.evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }));
  await expect(mark).toBeInViewport();
  const note = page.getByRole('button', { name: /a second crossing/ });
  await expect(note).toBeHidden();
  // Leave space for both the article list and the margin.
  await page.setViewportSize({ width: 2200, height: 760 });
  await expect(note).toBeInViewport();
  await expect.poll(async () => Math.abs((await note.boundingBox())!.y - (await mark.boundingBox())!.y)).toBeLessThan(2);
});

test('double-size text keeps the reader, review, settings and shortcut controls on screen', async ({ page, doppio }) => {
  const { dan, id } = await savedHighlight(doppio);
  await page.setViewportSize({ width: 390, height: 844 });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.evaluate(() => { document.documentElement.style.fontSize = '200%'; });
  await page.setViewportSize({ width: 320, height: 568 });
  await expect(page.getByRole('button', { name: 'More', exact: true })).toBeInViewport({ ratio: 1 });
  await page.goto(`${doppio.url}/#/read/${id}`);
  await expect(page.locator('.body mark').first()).toBeVisible();
  await expect(page.getByRole('toolbar', { name: 'Article' }).getByText('1', { exact: true })).toBeInViewport({ ratio: 1 });
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.soft(page.getByRole('button', { name: 'More actions' })).toBeInViewport({ ratio: 1 });

  await page.goto(`${doppio.url}/#/review`);
  await expect.soft(page.getByRole('button', { name: 'Finish' })).toBeInViewport({ ratio: 1 });

  await page.goto(`${doppio.url}/#/settings/reading`);
  const tabs = page.getByRole('navigation', { name: 'Settings sections' });
  await expect.soft(tabs.getByRole('link', { name: 'Reading' })).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('?');
  const help = page.getByRole('dialog', { name: 'Keyboard shortcuts' });
  await expect(help).toBeVisible();
  expect(await help.evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1);
});

test('reader controls and an unfinished note stay within reach when the window shrinks', async ({ page, doppio }) => {
  const { dan, id, api } = await savedHighlight(doppio);
  await page.setViewportSize({ width: 1150, height: 780 });
  await signInThroughTheUi(page, doppio, dan.username);
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/#/read/${id}`);
  await page.getByRole('button', { name: 'Appearance' }).click();
  const appearance = page.getByRole('dialog', { name: 'Appearance' });
  await expect(appearance).toBeVisible();
  await page.setViewportSize({ width: 700, height: 380 });
  await expect(appearance).toBeInViewport({ ratio: 1 });
  await page.keyboard.press('Escape');

  await page.setViewportSize({ width: 1150, height: 780 });
  await page.locator('.body mark').first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const note = editor.getByRole('textbox', { name: 'Note' });
  await note.fill('Look up the timetable');
  for (const size of [{ width: 844, height: 390 }, { width: 360, height: 640 }]) {
    await page.setViewportSize(size);
    await expect(editor).toBeInViewport({ ratio: 1 });
    await expect(editor.getByRole('button', { name: 'Done' })).toBeInViewport({ ratio: 1 });
    await expect(note).toHaveValue('Look up the timetable');
  }
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect.poll(async () => (await api.get('/highlights')).highlights[0].note).toBe('Look up the timetable');
});

test('shortening a wide window keeps the line being read on screen', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const paragraphs = '<p>The bridge is just around the bend.</p>'.repeat(60);
  const html = `<article><h1>Along the river</h1>${paragraphs}<p>The heron took flight.</p>${paragraphs}</article>`;
  await api.put(`/documents/${uuidv7()}`, { url: `${origin.url}/heron`, html, at: 1 });
  await page.setViewportSize({ width: 2560, height: 1800 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').click();
  const line = page.locator('.body p', { hasText: 'The heron' });
  await line.evaluate(async (el) => {
    await document.fonts.ready;
    scrollBy(0, el.getBoundingClientRect().top - innerHeight / 3 + 10);
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  });
  const distance = () => line.evaluate((el) => Math.abs(el.getBoundingClientRect().top + 10 - innerHeight / 3));
  expect(await distance()).toBeLessThan(2);
  await page.setViewportSize({ width: 2560, height: 540 });
  await expect.poll(distance).toBeLessThan(3);
  await expect(line).toBeInViewport({ ratio: 1 });
});

test('a large browser font leaves room for the article and its actions beside the list', async ({ page, doppio }) => {
  const { dan } = await savedHighlight(doppio);
  const chrome = await page.context().newCDPSession(page);
  await chrome.send('Page.setFontSizes', { fontSizes: { standard: 32 } });
  await page.setViewportSize({ width: 1200, height: 900 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').first().click();
  await expect(page.locator('.body mark')).toBeVisible();
  for (const width of [1200, 800, 1600, 1920, 2560]) {
    await page.setViewportSize({ width, height: 900 });
    await expect.poll(() => page.locator('.body').evaluate((el) => el.clientWidth), String(width)).toBeGreaterThan(320);
    await expect(page.locator('.reader').getByRole('button', { name: 'More actions' })).toBeInViewport({ ratio: 1 });
    await expect(page.locator('.reader').getByRole('link', { name: 'Open original' })).toBeInViewport({ ratio: 1 });
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  }
  await expect(page.locator('[data-pane]')).toBeVisible();
});

test('a text size override cannot push the reader controls past the window edge', async ({ page, doppio }) => {
  const { dan } = await savedHighlight(doppio);
  await page.setViewportSize({ width: 800, height: 760 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').first().click();
  await expect(page.locator('.body mark')).toBeVisible();
  for (const [width, size] of [[800, 200], [1200, 200], [1600, 150]] as const) {
    await page.evaluate((size) => { document.documentElement.style.fontSize = size + '%'; }, size);
    await page.setViewportSize({ width, height: 760 });
    await expect.poll(() => page.locator('.body').evaluate((el) => el.clientWidth)).toBeGreaterThan(220);
    await expect(page.locator('.reader').getByRole('button', { name: 'More actions' })).toBeInViewport({ ratio: 1 });
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth)).toBe(width);
  }
});

test('offline article and highlight tags merge with edits from another device across a restart', async ({ page, doppio, context }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, dan);
  const doc = uuidv7();
  const mark = uuidv7();
  const html = '<article><h1>A train ride</h1><p>Sunrise at the station</p></article>';
  await api.put(`/documents/${doc}`, { url: `${origin.url}/train`, html, at: 1 });
  await api.put(`/highlights/${mark}`, { document_id: doc, quote: 'Sunrise', at: 2 });
  await signInThroughTheUi(page, doppio, dan.username);
  await page.locator('.row a.open').click();
  const words = page.locator(`mark[data-hid="${mark}"]`).first();
  await expect(words).toBeVisible();
  await installApp(page);
  await context.setOffline(true);
  const byline = page.locator('.byline');
  await byline.getByRole('button', { name: 'Add a tag' }).click();
  const field = byline.getByRole('combobox', { name: 'Add a tag' });
  await field.fill('train');
  await field.press('Enter');
  await expect(byline.getByRole('button', { name: 'Remove tag train' })).toBeVisible();
  await field.blur();
  await words.focus();
  await words.press('Enter');
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const input = editor.getByRole('combobox', { name: 'Add a tag' });
  await expect(editor).toBeVisible();
  await input.fill('morning');
  await input.press('Enter');
  await expect(editor.getByRole('button', { name: 'Remove tag morning' })).toBeVisible();
  await editor.getByRole('button', { name: 'Done' }).click();
  await page.reload();
  await expect(byline.getByRole('button', { name: 'Remove tag train' })).toBeVisible();
  for (const path of [`/documents/${doc}`, `/highlights/${mark}`]) await api.patch(path, { tags: ['desk'], at: Date.now() });
  await context.setOffline(false);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(async () => (await api.get(`/documents/${doc}`)).tags).toEqual(['desk', 'train']);
  await expect.poll(async () => (await api.get('/highlights')).highlights[0].tags).toEqual(['desk', 'morning']);
  await expect(byline.getByRole('button', { name: 'Remove tag desk' })).toBeVisible();
  await expect(byline.getByRole('button', { name: 'Remove tag train' })).toBeVisible();
  await words.click();
  await expect(editor.getByRole('button', { name: 'Remove tag desk' })).toBeVisible();
  await expect(editor.getByRole('button', { name: 'Remove tag morning' })).toBeVisible();
});
