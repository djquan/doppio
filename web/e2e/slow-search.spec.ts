import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi, signOutThroughTheUi, test } from './support/test.ts';

test('an offline restart can find a passage beyond the excerpt without visiting its links', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const title = 'The lighthouse keeper';
  const html = `<article><h1>${title}</h1>${'<p>A long afternoon by the sea.</p>'.repeat(250)}
    <p>The <a href="https://example.test/secretpath">marble</a> stair leads to a ca<em>fé</em> &amp; terrace.</p></article>`;
  const doc = await api.put(`/documents/${uuidv7()}`, { title, url: 'https://example.test/shore', html, at: 1 });
  expect(doc.excerpt).not.toContain('terrace');
  await signInThroughTheUi(page, doppio, user.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await context.setOffline(true);
  const workers: string[] = [];
  const external: string[] = [];
  page.on('worker', (w) => workers.push(w.url()));
  page.on('request', (req) => {
    if (new URL(req.url()).hostname === 'example.test') external.push(req.url());
  });
  await page.goto(`${doppio.url}/#/search?q=keeper%20cafe%20terrace`);
  await page.reload();
  await expect(page.locator('.hits a')).toContainText(title);
  await expect(page.locator('.hits b')).toHaveText(['café', 'terrace']);
  await expect(page.locator('.offline')).toContainText('downloaded text');
  expect(workers.some((url) => url.includes('search.worker'))).toBe(true);
  const loaded = workers.length;
  const input = page.getByRole('searchbox');
  await input.fill('secretpath');
  await input.press('Enter');
  await expect(page.getByText('Nothing matches secretpath.')).toBeVisible();
  expect(workers).toHaveLength(loaded);
  await input.fill('keeper');
  await input.press('Enter');
  await expect(page.locator('.hits a')).toContainText(title);
  expect(workers).toHaveLength(loaded);
  await page.goto(doppio.url + '/#/inbox');
  await expect(page.locator('.row a.open')).toBeVisible();
  await expect.poll(() => page.workers().filter((w) => w.url().includes('search.worker')).length).toBe(0);
  expect(external).toEqual([]);
});

test('a repeated offline search sees a tag saved in another tab without starting another worker', async ({ page, doppio, context }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  await api.put('/documents/' + id, { title: 'Marsh journal', url: 'https://example.org/marsh', html: '<article><p>A heron at dusk.</p></article>', at: 1 });
  await signInThroughTheUi(page, doppio, user.username);
  await installApp(page);
  await expect.poll(() => bodiesStored(page, id)).toBe(1);
  const tab = await context.newPage();
  await tab.goto(doppio.url + '/#/read/' + id);
  await expect(tab.locator('.body')).toContainText('A heron');
  await context.setOffline(true);
  const workers: string[] = [];
  page.on('worker', (w) => workers.push(w.url()));
  await page.goto(doppio.url + '/#/search?q=estuary');
  await expect(page.getByText('Nothing matches estuary.')).toBeVisible();
  const byline = tab.locator('.byline');
  await byline.getByRole('button', { name: 'Add a tag' }).click();
  const field = byline.getByRole('combobox', { name: 'Add a tag' });
  await field.fill('estuary');
  await field.press('Enter');
  await expect(byline.getByRole('button', { name: 'Remove tag estuary' })).toBeVisible();
  const search = page.getByRole('searchbox');
  await search.fill('estuar');
  await search.press('Enter');
  await expect(page.locator('.hits a')).toContainText('Marsh journal');
  expect(workers.filter((url) => url.includes('search.worker'))).toHaveLength(1);
});

test('a new sign-in never shows search results saved by the previous session', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  await api.put(`/documents/${id}`, {
    url: 'https://example.org/journal', title: 'Marsh journal', html: '<article><p>Marsh journal.</p></article>', at: 1,
  });
  await signInThroughTheUi(page, doppio, user.username);
  const search = `${doppio.url}/#/search?q=marsh`;
  await page.goto(search);
  await expect(page.locator('.hits a')).toContainText('Marsh journal');
  await signOutThroughTheUi(page, doppio.url);
  await api.del(`/documents/${id}`);
  await page.getByLabel('Username').fill(user.username);
  await page.getByLabel('Password').fill(user.password);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();

  // Even a single paint of a deleted hit before the empty answer arrives is stale.
  const appeared = await page.evaluate(() => new Promise<boolean>((resolve) => {
    const observer = new MutationObserver(() => {
      const hit = document.querySelector('.hits a');
      if (hit || document.querySelector('.empty')?.textContent?.includes('Nothing matches')) {
        observer.disconnect();
        resolve(Boolean(hit));
      }
    });
    observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    location.hash = '#/search?q=marsh';
  }));
  expect(appeared).toBe(false);
  await expect(page.getByText('Nothing matches marsh.')).toBeVisible();
});

test('a pasted passage uses the same word limits offline and leaves search usable', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const word = 'a'.repeat(64);
  await authed(doppio.url, user).put(`/documents/${uuidv7()}`, {
    url: 'https://example.org/samples', title: 'Samples', html: `<article><p>Sample ${word}.</p></article>`, at: 1,
  });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(`${doppio.url}/#/search`);
  const input = page.getByRole('searchbox');
  await expect(input).toBeVisible();
  await page.context().setOffline(true);
  await input.fill('a'.repeat(45_000));
  await input.press('Enter');
  await expect(page.locator('.hits b')).toHaveText(word);
  await input.fill('sample '.repeat(12) + 'missing');
  await input.press('Enter');
  await expect(page.locator('.hits b')).toHaveText('Samples');
  await input.fill('missing');
  await expect(page.getByText('Nothing matches missing.')).toBeVisible();
});

test('a search submitted with Enter survives a reload', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  await authed(doppio.url, user).put(`/documents/${uuidv7()}`, {
    url: 'https://example.org/shore', title: 'Morning tide', html: '<article><p>The morning tide is coming in.</p></article>', at: 1,
  });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(`${doppio.url}/#/search`);
  const input = page.getByRole('searchbox');
  await input.fill('morning tide');
  await input.press('Enter');
  const hit = page.locator('.hits a');
  await expect(hit).toContainText('Morning tide');
  await hit.click();
  await expect(page.locator('.body')).toContainText('The morning tide is coming in.');
  await page.goBack();
  await expect(input).toHaveValue('morning tide');
  await page.reload();
  await expect(input).toHaveValue('morning tide');
  await expect(hit).toContainText('Morning tide');
});

test('a server that goes quiet does not keep the articles on this device from being found', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.locator('main li').first()).toBeVisible();
  await page.goto(`${fx.url}/#/search`);
  await expect(page.getByRole('searchbox')).toBeVisible();
  fx.mode = 'hang';
  await page.getByRole('searchbox').fill('basket');
  await expect(page.getByText('Type a few words.')).toBeHidden();
  await expect(page.getByRole('status').filter({ hasText: 'The server has not answered yet.' })).toBeVisible({ timeout: 4000 });
  await expect(page.locator('.hits li').first()).toContainText('One basket, two spouts');

  await page.getByRole('searchbox').fill('zzzz');
  await expect(page.getByText('Nothing matches zzzz.')).toBeVisible({ timeout: 4000 });

  // Words that were not looked for yet are not said to be missing.
  await page.evaluate(() => {
    const w = window as unknown as { said: string[] };
    w.said = [];
    new MutationObserver(() => w.said.push(document.querySelector('.empty')?.textContent ?? '')).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await page.getByRole('searchbox').fill('basket');
  await expect(page.locator('.hits li').first()).toContainText('One basket, two spouts', { timeout: 4000 });
  await expect(page.locator('.hits')).toHaveAttribute('aria-busy', 'false');
  expect(await page.evaluate(() => (window as unknown as { said: string[] }).said.filter((t) => t.includes('Nothing matches basket')))).toEqual([]);
});

test('a late answer takes the place of what this device found', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  const save = (name: string, title: string, last: string, location: 'inbox' | 'archive') =>
    authed(doppio.url, dan).put(`/documents/${uuidv7()}`, {
      url: `https://coffee.example.net/${name}`,
      location,
      at: Date.now(),
      html: `<html><head><title>${title}</title></head><body><article><h1>${title}</h1>${'<p>The water runs through the grounds and into the cup below, a little at a time.</p>'.repeat(20)}<p>${last}</p></article></body></html>`,
    });
  await save('basket', 'What a basket does', 'That is all.', 'inbox');
  // Only the server can find a passage in an article that was never downloaded.
  await save('deep', 'What the water does', 'Basket after basket, the basket fills. '.repeat(20), 'archive');
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.locator('main li')).toHaveCount(1);
  await expect.poll(() => bodiesStored(page)).toBe(1);
  await page.goto(`${doppio.url}/#/search`);
  let answer = () => {};
  const held = new Promise<void>((ok) => (answer = ok));
  await page.route('**/api/v1/search?*', async (route) => {
    await held;
    await route.continue();
  });
  await page.getByRole('searchbox').fill('basket');
  const waiting = page.getByText('The server has not answered yet.');
  const hits = page.locator('.hits li');
  await expect(waiting).toBeVisible({ timeout: 4000 });
  await expect(hits).toHaveText([/What a basket does/]);
  await hits.getByRole('link').focus();
  answer();
  await expect(waiting).toBeHidden();
  await expect(hits).toHaveCount(2);
  await expect(hits.filter({ hasText: 'What a basket does' }).getByRole('link')).toBeFocused();
  await expect(page.getByText('You are offline')).toBeHidden();
});

test('the focus stays with its article when a late answer moves it', async ({ page, doppio }) => {
  const dan = await setupAdmin(doppio.url, doppio.setupToken);
  // The newest has the word most often, so the server puts first what the device puts last.
  for (const [i, often] of [0, 10, 30].entries()) {
    await authed(doppio.url, dan).put(`/documents/${uuidv7()}`, {
      url: `https://coffee.example.net/${i}`,
      at: Date.now() + i,
      html: `<html><head><title>Basket ${i}</title></head><body><article><h1>Basket ${i}</h1><p>${'The water runs into the cup below. '.repeat(60 - often)}</p><p>${'The basket fills with it slowly. '.repeat(often)}</p></article></body></html>`,
    });
  }
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.locator('main li')).toHaveCount(3);
  await page.goto(`${doppio.url}/#/search`);
  await expect(page.getByRole('searchbox')).toBeVisible();
  let answer = () => {};
  await page.route('**/api/v1/search?*', async (route) => {
    await new Promise<void>((ok) => (answer = ok));
    await route.continue();
  });
  const hits = page.locator('.hits li a');
  const order = () => hits.evaluateAll((all) => all.map((a) => a.getAttribute('href')));
  let moved = false;
  for (let i = 0; i < 3; i++) {
    await page.getByRole('searchbox').fill('');
    await expect(hits).toHaveCount(0);
    await page.getByRole('searchbox').fill('basket');
    await expect(page.getByText('The server has not answered yet.')).toBeVisible({ timeout: 4000 });
    const before = await order();
    await hits.nth(i).focus();
    answer();
    await expect(page.getByText('The server has not answered yet.')).toBeHidden();
    moved ||= String(await order()) !== String(before);
    await expect(page.locator(`.hits a[href="${before[i]}"]`)).toBeFocused();
  }
  expect(moved).toBe(true);
});

test('search remembers the chosen results on return, reload and an offline switch', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  await api.put(`/documents/${id}`, {
    url: 'https://example.org/coast', title: 'Harbour at dawn', html: '<article><p>The harbour at dawn is very quiet.</p></article>', at: 1,
  });
  // Each kind has its own ids. Both rows must be reachable when they coincide.
  await api.put(`/highlights/${id}`, { document_id: id, quote: 'harbour at dawn', note: 'Harbour walk', at: 2 });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(`${doppio.url}/#/search`);
  const filter = (name: string) => page.getByRole('radio', { name, exact: true });
  const input = page.getByRole('searchbox');
  const hits = page.locator('.hits a');
  await expect(filter('All')).toBeChecked();
  await input.fill('harbour');
  await expect(hits).toHaveCount(2);
  await filter('Highlights').check();
  await expect(hits).toHaveCount(1);
  await expect(hits).toHaveAttribute('href', `#/read/${id}?h=${id}`);
  await expect(page.locator('.offline')).toHaveCount(0);
  await hits.click();
  await expect(page.locator('.body mark').first()).toHaveText('harbour at dawn');
  await page.goBack();
  await expect(filter('Highlights')).toBeChecked();
  await expect(input).toHaveValue('harbour');
  await page.reload();
  await expect(filter('Highlights')).toBeChecked();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText('Highlight');
  await page.context().setOffline(true);
  await filter('Articles').check();
  await expect(page.locator('.offline')).toContainText('offline');
  await expect(hits).toHaveCount(1);
  await expect(hits).toHaveAttribute('href', `#/read/${id}`);
  await filter('Highlights').check();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText('Harbour at dawn');
  await expect(hits).toContainText('Highlight');
  await filter('All').check();
  await expect(hits).toHaveCount(2);
});

test('changing search filters while a reply is late cannot bring back an article', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const id = uuidv7();
  await api.put(`/documents/${id}`, {
    url: 'https://example.org/post', title: 'Tide tables', html: '<article><p>Read the tide tables carefully.</p></article>', at: 1,
  });
  await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote: 'tide tables', at: 2 });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.locator('.row a.open')).toBeVisible();
  await page.goto(`${doppio.url}/#/search`);
  let release = () => {};
  const held = new Promise<void>((ok) => (release = ok));
  await page.route('**/api/v1/search?*', async (route) => {
    if (new URL(route.request().url()).searchParams.get('scope') === 'articles') await held;
    await route.continue();
  });
  await page.getByRole('radio', { name: 'Articles' }).check();
  await page.getByRole('searchbox').fill('tide');
  const hits = page.locator('.hits a');
  await expect(page.locator('.offline')).toContainText('has not answered');
  await expect(hits).toHaveAttribute('href', `#/read/${id}`);
  await page.getByRole('radio', { name: 'Highlights' }).check();
  await expect(hits).toContainText('Highlight');
  await expect(page.locator('.offline')).toHaveCount(0);
  const reply = page.waitForResponse((r) => new URL(r.url()).searchParams.get('scope') === 'articles');
  release();
  await (await reply).finished();
  await expect(hits).toHaveCount(1);
  await expect(hits).toContainText('Highlight');
});
