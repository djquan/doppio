import { cpSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { createServer as listen, type AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { serve } from '../src/testing/http-server.ts';
import { authed, invite, setupAdmin, type Account } from './support/api.ts';
import { connect, connected, library, startExtension, type Extension } from './support/extension.ts';
import { startLine, type Line } from './support/line.ts';
import { startDoppio } from './support/server.ts';
import { expect, test as base } from './support/test.ts';

const prose = (about: string) =>
  ['First', 'Second', 'Third', 'Fourth'].map((n) => `<p>${n} paragraph about ${about}, long enough that a reader keeps it, with a comma, and with a few more words so that it scores like prose does.</p>`).join('');
const html = (title: string, body: string) => `<!doctype html><html><head><title>${title}</title></head><body>${body}</body></html>`;

/** A site that shows its article only to someone who signed in. */
async function startMembersSite() {
  const seen: string[] = [];
  const server: Server = createServer((req, res) => {
    seen.push(req.url!);
    const member = req.headers.cookie?.includes('member=yes');
    if (req.url === '/sign-in') return void res.writeHead(302, { 'set-cookie': 'member=yes; Path=/', location: '/story' }).end();
    if (req.url === '/sign-out') return void res.writeHead(302, { 'set-cookie': 'member=no; Path=/', location: '/story' }).end();
    if (req.url === '/moves') return void res.writeHead(200, { 'content-type': 'text/html' }).end(html('Moves', `<article><h1>Moves</h1>${prose('trams')}</article>`));
    if (req.url === '/never-done') return void res.writeHead(200, { 'content-type': 'text/html' }).write(`<title>Slow</title><article><h1>Slow</h1>${prose('snails')}</article>`);
    if (req.url === '/file.pdf') return void res.writeHead(200, { 'content-type': 'text/plain' }).end('not a page');
    res.writeHead(200, { 'content-type': 'text/html' });
    if (req.url === '/empty') return void res.end(html('An app', '<canvas></canvas>'));
    res.end(
      member
        ? html('For members', `<meta name="csrf-token" content="metasecret"><article><h1>For members</h1>${prose('kettles')}<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw="><noscript><img src="/far-down.jpg" alt="Far down"></noscript><form><input type="hidden" name="csrf" value="formsecret"><button value="buttonsecret">Send</button></form><!-- commentsecret --><iframe srcdoc="framesecret"></iframe><p onclick="go('handlersecret')">A line that can be pressed.</p><noscript><img src="/dot.gif"><input value="noscriptsecret"></noscript></article><script type="application/ld+json">{"@context":"https://schema.org","@type":"Article","headline":"For members","author":{"@type":"Person","name":"Ada Kettle"}}</script><script>document.querySelector('article').insertAdjacentHTML('beforeend', '<p>Written by a script, with scriptwords in it, and long enough to be kept as a part of this article.</p>'); const key = 'scriptsecret';</script>`)
        : html('Sign in', `<article><h1>Sign in</h1>${prose('passwords')}</article>`),
    );
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://localhost:${(server.address() as AddressInfo).port}`, seen, stop: () => new Promise<void>((ok) => (server.closeAllConnections(), server.close(() => ok()))) };
}

type Site = Awaited<ReturnType<typeof startMembersSite>>;
const test = base.extend<{ ext: Extension; site: Site; line: Line; dan: Account }>({
  ext: async ({ doppio, site, line }, use) => {
    const ext = await startExtension(doppio.url, line.url, site.url.replace('localhost', '127.0.0.1'));
    await use(ext);
    await ext.stop();
  },
  site: async ({}, use) => {
    const site = await startMembersSite();
    await use(site);
    await site.stop();
  },
  line: async ({ doppio }, use) => {
    const line = await startLine(doppio.url);
    await use(line);
    await line.stop();
  },
  dan: async ({ doppio }, use) => use(await setupAdmin(doppio.url, doppio.setupToken)),
});
test.skip(({ isMobile }) => isMobile, 'Chrome on a phone has no extensions');

test('saving an article leaves unsent rich text and plain text drafts in the page', async ({ ext, site, line, dan }) => {
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  await page.evaluate(() => {
    document.querySelector('article')!.insertAdjacentHTML('beforeend', `
      <div contenteditable="true"></div>
      <div contenteditable=""></div>
      <div contenteditable="plaintext-only"></div>
      <p contenteditable="false">Published comment</p>
    `);
  });
  const editors = page.locator('div[contenteditable]');
  for (let i = 0; i < 3; i++) await editors.nth(i).fill('Unsent reply ' + i);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  const put = line.sent.find((r) => r.method === 'PUT')!;
  expect(put.body).toContain('Published comment');
  expect(put.body).toContain('kettles');
  expect(put.body.includes('Unsent reply'), 'draft text left the browser').toBe(false);
  await expect(editors).toHaveText(['Unsent reply 0', 'Unsent reply 1', 'Unsent reply 2']);
});

test('a whole document being edited is saved only as a link', async ({ ext, site, line, dan }) => {
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  await page.evaluate(() => {
    document.designMode = 'on';
    document.title = 'Unfinished draft';
    document.querySelector('article')!.append('Unpublished words');
  });
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Only the link was saved');
  const put = line.sent.find((r) => r.method === 'PUT')!;
  expect(JSON.parse(put.body)).toMatchObject({ url: `${site.url}/story` });
  expect(put.body).not.toContain('Unfinished draft');
  expect(put.body).not.toContain('Unpublished words');
  expect(JSON.parse(put.body)).not.toHaveProperty('html');
});

test('one press saves a page behind a login, as its reader sees it', async ({ ext, doppio, site, line, dan }) => {
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  await expect(page.getByText('scriptwords')).toBeVisible();
  const visits = site.seen.length;
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  expect(await popup.text()).toContain('For members');

  const [doc] = await library(doppio.url, dan);
  expect(doc).toMatchObject({ title: 'For members', author: 'Ada Kettle', location: 'inbox', content_state: 'ready', url: `${site.url}/story` });
  const body = (await authed(doppio.url, dan).get(`/documents/${doc.id}/content`)).html as string;
  expect(body).toContain('kettles');
  expect(body).toContain('scriptwords');
  expect(body, 'a picture that had not loaded').toContain('alt="Far down"');
  const put = line.sent.find((r) => r.method === 'PUT')!;
  expect(put.body, 'what leaves the browser').toContain('kettles');
  expect(put.body).not.toContain('secret');
  expect(site.seen.length, 'the server did not visit the site').toBe(visits);

  await popup.press('Later');
  await expect.poll(async () => (await library(doppio.url, dan))[0].location).toBe('later');
  line.delay = 1000;
  await popup.press('Archive');
  await popup.close();
  await expect.poll(async () => (await library(doppio.url, dan))[0].location, 'a change made just before the popup closed').toBe('archive');
});

test('a page saved before as its login page gets its text, and is not saved twice', async ({ ext, doppio, site, dan }) => {
  const api = authed(doppio.url, dan);
  await api.put('/documents/01900000-0000-7000-8000-000000000001', { url: `${site.url}/story`, location: 'later', at: 1 });
  await expect.poll(async () => (await library(doppio.url, dan))[0].title).toBe('Sign in');
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Already in Doppio');
  expect(await popup.text()).toContain('For members');
  expect(await popup.text()).not.toContain('Remove');
  const docs = await library(doppio.url, dan);
  expect(docs).toHaveLength(1);
  expect((await api.get(`/documents/${docs[0].id}/content`)).html).toContain('kettles');
});

test('a save can be tagged and taken back', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  await popup.run(`(() => {
    const field = document.querySelector('input[aria-label="Add a tag"]');
    field.value = 'Coffee';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  })()`);
  await expect.poll(async () => (await library(doppio.url, dan))[0].tags).toEqual(['coffee']);
  await popup.press('Remove');
  await expect.poll(popup.text).toContain('Removed');
  expect(await library(doppio.url, dan)).toEqual([]);
  await popup.press('Save again');
  await expect.poll(async () => (await library(doppio.url, dan)).length).toBe(1);
});

test('what has nothing to read is saved as a link, and says so', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  for (const path of ['/empty', '/file.pdf']) {
    const page = await ext.context.newPage();
    await page.goto(site.url + path);
    const popup = await ext.pressOn(page);
    await expect.poll(popup.text).toContain('Only the link was saved');
    await popup.close();
  }
  expect((await library(doppio.url, dan)).map((d) => d.url).sort()).toEqual([`${site.url}/empty`, `${site.url}/file.pdf`]);
});

test('it says why a page was not saved, and what to do', async ({ ext, doppio, site, dan }) => {
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  let popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Connect to your Doppio');
  await popup.close();

  await connected(ext, doppio.url, dan);
  const own = await ext.context.newPage();
  await own.goto('about:blank');
  popup = await ext.pressOn(own);
  await expect.poll(popup.text).toContain('Nothing to save here');
  await popup.close();

  const api = authed(doppio.url, dan);
  const [token] = await api.get('/tokens');
  await api.del(`/tokens/${token.id}`);
  popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('does not accept the token any more');
  await popup.close();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await expect(options.getByRole('alert')).toContainText('does not accept the token any more');
  await expect(options.getByLabel('Address of your Doppio')).toHaveValue(doppio.url);
  await options.close();

  await doppio.stop();
  popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('does not answer');
  expect(await popup.text()).toContain('Try again');
});

test('a redirected save stays private and can be tried again', async ({ ext, doppio, line, site, dan }) => {
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  const proxy = await serve((req, res) => {
    if (req.url === '/elsewhere') return void res.writeHead(503).end();
    res.writeHead(307, { location: '/elsewhere' }).end();
  });
  try {
    line.to = proxy.url;
    const popup = await ext.pressOn(page);
    await expect.poll(popup.text).toContain('Try again');
    expect(line.sent.some((r) => r.method === 'PUT')).toBe(true);
    expect(line.sent.some((r) => r.path === '/elsewhere')).toBe(false);
    expect(await library(doppio.url, dan)).toHaveLength(0);
    line.to = doppio.url;
    await popup.press('Try again');
    await expect.poll(popup.text).toContain('Saved');
    expect(await library(doppio.url, dan)).toHaveLength(1);
  } finally {
    proxy.close();
  }
});

test('it does not connect with a wrong token or address, and can be disconnected', async ({ ext, doppio, site, dan }) => {
  let page = await connect(ext, doppio.url, 'dpt_wrong');
  await expect(page.getByRole('alert')).toContainText('does not know this token');
  await page.close();
  page = await connect(ext, site.url.replace('localhost', '127.0.0.1'), dan.token);
  await expect(page.getByRole('alert')).toContainText('No Doppio answers');
  await page.close();
  page = await connect(ext, 'not an address', dan.token);
  await expect(page.getByRole('alert')).toContainText('Enter a server address without a username or password');
  await page.close();

  page = await connect(ext, `${doppio.url}/#/inbox`, dan.token);
  await expect(page.getByRole('heading', { name: 'Connected as dan' })).toBeFocused();
  await page.reload();
  await expect(page.getByText(doppio.url)).toBeVisible();
  await page.getByRole('button', { name: 'Disconnect' }).click();
  await expect(page.getByLabel('Address of your Doppio')).toBeFocused();
  await page.reload();
  await expect(page.getByLabel('API token')).toBeVisible();
});

test('a server address containing a username never receives the token', async ({ ext, line, dan }) => {
  const url = new URL(line.url);
  url.username = 'reader';
  const options = await connect(ext, url.href, dan.token);
  const alert = options.getByRole('alert');
  await expect.poll(async () => line.sent.length > 0 || await alert.isVisible()).toBe(true);
  expect(line.sent).toEqual([]);
  await expect(alert).toContainText('Enter a server address without a username or password');
});

test('connection settings stay with the request until the server answers', async ({ ext, line, dan }) => {
  line.lag = 1500;
  const options = await connect(ext, line.url, dan.token);
  await expect.poll(() => line.sent.length).toBeGreaterThan(0);
  await expect(options.getByLabel('Address of your Doppio')).toBeDisabled();
  await expect(options.getByLabel('API token')).toBeDisabled();
  await expect(options.getByRole('heading', { name: 'Connected as dan' })).toBeVisible();
});

test('a failed or a moved connection leaves permission for the right Doppio', async ({ ext, doppio, line, dan }) => {
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  const stored = { server: doppio.url, token: 'dpt_revoked', username: 'dan' };
  await options.evaluate((connection) => (globalThis as any).chrome.storage.local.set({ connection }), stored);
  const forgottenBy = async (server: string, token: string, answer: string) => {
    await options.reload();
    await expect(options.getByRole('alert')).toContainText('does not accept the token any more');
    await options.evaluate(() => {
      const page = globalThis as any;
      const remove = page.chrome.permissions.remove.bind(page.chrome.permissions);
      page.forgotten = [];
      page.chrome.permissions.remove = (what: { origins: string[] }) => (page.forgotten.push(...what.origins), remove(what));
    });
    await options.getByLabel('Address of your Doppio').fill(server);
    await options.getByLabel('API token').fill(token);
    await options.getByRole('button', { name: 'Connect' }).click();
    await expect(options.getByText(answer)).toBeVisible();
    return options.evaluate(() => (globalThis as any).forgotten);
  };
  expect(await forgottenBy(doppio.url, 'dpt_mistyped', 'does not know this token')).toEqual([]);
  expect(await forgottenBy(line.url, 'dpt_mistyped', 'does not know this token')).toEqual([`${line.url}/*`]);
  expect(await forgottenBy(line.url, dan.token, 'Connected as dan')).toEqual([`${doppio.url}/*`]);
});

test('connecting checks the token access without sending a write', async ({ ext, doppio, line, dan }) => {
  const { secret } = await authed(doppio.url, dan).post('/tokens', { name: 'reader', read_only: true });
  const options = await connect(ext, line.url, secret);
  await expect(options.getByRole('alert')).toContainText('This token is read-only.');
  await connected(ext, line.url, dan);
  expect(line.sent.map((r) => [r.method, r.path])).toEqual([['GET', '/api/v1/me'], ['GET', '/api/v1/me']]);
});

test('a read-only token is refused when connecting, and one that got in says what to do', async ({ ext, doppio, site, dan }) => {
  const api = authed(doppio.url, dan);
  const { secret } = await api.post('/tokens', { name: 'assistant', read_only: true });
  const options = await connect(ext, doppio.url, secret);
  await expect(options.getByRole('alert')).toContainText('This token is read-only. The extension needs one with full access');
  expect(await options.evaluate(() => (globalThis as any).chrome.storage.local.get('connection'))).toEqual({});
  await connected(ext, doppio.url, dan);
  expect(await api.get('/tokens'), 'the check took no token away').toHaveLength(2);

  // Version 1.0.0 took any token.
  await options.reload();
  await expect(options.getByRole('heading', { name: 'Connected as dan' })).toBeVisible();
  await options.evaluate((connection) => (globalThis as any).chrome.storage.local.set({ connection }), { server: doppio.url, token: secret, username: 'dan' });
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('The extension has a read-only token');
  await options.reload();
  await expect(options.getByRole('alert')).toContainText('This token is read-only.');
  await expect(options.getByLabel('API token')).toBeVisible();
});

test('closing the popup at once does not lose the page, and a failure then shows on the button', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  let popup = await ext.pressOn(page);
  await expect.poll(popup.text).not.toBe('');
  await popup.close();
  await expect.poll(async () => (await library(doppio.url, dan)).length).toBe(1);
  expect(await ext.badge(page)).toBe('');

  await doppio.stop();
  const hanging = listen((socket) => void setTimeout(() => socket.destroy(), 1000));
  await new Promise<void>((ok) => hanging.listen(Number(new URL(doppio.url).port), '127.0.0.1', ok));
  popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saving');
  await popup.close();
  await expect.poll(() => ext.badge(page)).toBe('!');
  hanging.close();
  popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Not saved');
  await expect.poll(() => ext.badge(page)).toBe('');
});

test('a page saved before is only replaced when asked, also when its reader is signed out by now', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  const press = async (path: string, says: string) => {
    await page.goto(site.url + path);
    const popup = await ext.pressOn(page);
    await expect.poll(popup.text).toContain(says);
    return popup;
  };
  const text = async () => (await authed(doppio.url, dan).get(`/documents/${(await library(doppio.url, dan))[0].id}/content`)).html as string;
  await (await press('/sign-in', 'Saved')).close();
  const popup = await press('/sign-out', 'Already in Doppio');
  expect(await popup.text()).toContain('For members');
  expect(await text()).toContain('kettles');
  await popup.press('Replace copy');
  await expect.poll(popup.text).toContain('Replaced');
  expect(await popup.run('document.activeElement.innerText')).toBe('Replaced');
  expect(await text()).toContain('passwords');
  await popup.close();

  const [doc] = await library(doppio.url, dan);
  await authed(doppio.url, dan).put('/highlights/01900000-0000-7000-8000-000000000009', { document_id: doc.id, quote: 'paragraph about passwords', color: 'yellow', at: 2 });
  const last = await press('/sign-in', 'Already in Doppio');
  await last.press('Replace copy');
  await expect.poll(last.text).toContain('a highlight is in the text that is saved');
  expect(await text()).toContain('passwords');
});

test('a popup left open cannot send a private page to a different account', async ({ ext, doppio, site, dan }) => {
  const eve = await invite(doppio.url, dan, 'eve');
  await connected(ext, doppio.url, dan);
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);
  const first = await ext.pressOn(page);
  await expect.poll(first.text).toContain('Saved');
  await first.close();
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Already in Doppio');

  await options.evaluate((connection) => chrome.storage.local.set({ connection }), { server: doppio.url, token: eve.token, username: eve.username });
  await popup.press('Replace copy');
  await expect.poll(popup.text).toContain('The connected account changed');
  expect(await library(doppio.url, eve)).toHaveLength(0);
  expect(await library(doppio.url, dan)).toHaveLength(1);
});

test('finishing a save after switching accounts does not enable highlighting for the new account', async ({ ext, doppio, site, line, dan }) => {
  const eve = await invite(doppio.url, dan, 'eve');
  await connected(ext, line.url, dan);
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/sign-in`);

  line.lag = 1800;
  const popup = await ext.pressOn(page);
  await expect.poll(async () => (await library(doppio.url, dan)).length).toBe(1);
  await options.evaluate((connection) => chrome.storage.local.set({ connection }), { server: line.url, token: eve.token, username: eve.username });
  await expect.poll(popup.text).toContain('Saved');
  expect(await popup.text()).not.toContain('Select text on the page to highlight it');
  expect(await library(doppio.url, eve)).toHaveLength(0);
});

test('two pages of a site that routes by the fragment are two documents', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  for (const route of ['alpha', 'beta']) {
    await page.goto(`${site.url}/moves#/${route}`);
    const popup = await ext.pressOn(page);
    await expect.poll(popup.text).toContain('Saved');
    await popup.close();
  }
  expect((await library(doppio.url, dan)).map((d) => d.url).sort()).toEqual(['alpha', 'beta'].map((r) => `${site.url}/moves#/${r}`));
});

test('a page is saved under the address it has when it is read', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/moves`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  await page.evaluate(() => {
    history.pushState(null, '', '/moved');
    document.querySelector('h1')!.textContent = 'Moved';
    document.title = 'Moved';
  });
  await popup.press('Remove');
  await expect.poll(popup.text).toContain('Removed');
  await popup.press('Save again');
  await expect.poll(async () => (await library(doppio.url, dan)).map((d) => [d.url, d.title])).toEqual([[`${site.url}/moved`, 'Moved']]);
});

test('a page that never stops loading is saved', async ({ ext, doppio, site, dan }) => {
  await connected(ext, doppio.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/never-done`, { waitUntil: 'commit' });
  await expect(page.getByText('First paragraph about snails')).toBeVisible();
  let popup = await ext.pressOn(page);
  await expect.poll(popup.text).toMatch(/Saved|had only just started to load/);
  if (!(await popup.text()).includes('Saved')) {
    await popup.close();
    popup = await ext.pressOn(page);
    await expect.poll(popup.text).toContain('Saved');
  }
  expect((await library(doppio.url, dan))[0].content_state).toBe('ready');
});

test('a page that takes too long to send is kept as a link', async ({ ext, doppio, site, line, dan }) => {
  test.setTimeout(90_000);
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  line.delay = 60_000;
  const popup = await ext.pressOn(page);
  await expect.poll(() => line.sent.filter((r) => r.method === 'PUT').length).toBe(1);
  line.delay = 0;
  await expect.poll(popup.text, { timeout: 40_000 }).toContain('Saved');
  const puts = line.sent.filter((r) => r.method === 'PUT');
  expect(puts).toHaveLength(2);
  expect(puts[1]!.path, 'a repeat of the same save').toBe(puts[0]!.path);
  expect(await library(doppio.url, dan)).toHaveLength(1);
});

test('tags changed right after each other all stay', async ({ ext, doppio, site, line, dan }) => {
  await connected(ext, line.url, dan);
  await authed(doppio.url, dan).put('/documents/01900000-0000-7000-8000-000000000001', { url: `${site.url}/story`, tags: ['a', 'b', 'c'], at: 1 });
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Already in Doppio');
  const [saved] = await library(doppio.url, dan);
  await authed(doppio.url, dan).patch(`/documents/${saved.id}`, { tags: ['a', 'b', 'c', 'phone'], at: Date.now() });
  line.delay = 400;
  await popup.run(`(() => {
    const field = document.querySelector('input[aria-label="Add a tag"]');
    field.focus();
    field.value = 'fresh';
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.blur();
  })()`);
  await popup.press('Remove tag a');
  await popup.press('Remove tag b');
  await popup.close();
  await expect.poll(async () => (await library(doppio.url, dan))[0].tags.sort()).toEqual(['c', 'fresh', 'phone']);
});

test('a page goes to the person whose token it is, whoever is signed in to the web app', async ({ ext, doppio, site, line, dan }) => {
  const { code } = await authed(doppio.url, dan).post('/invites');
  const app = await ext.context.newPage();
  await app.goto(`${line.url}/#/join/${code}`);
  await app.evaluate(async (invite) => {
    const res = await fetch('/api/v1/invites/accept', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: invite, username: 'eve', password: 'long enough for eve' }) });
    if (!res.ok) throw new Error(await res.text());
  }, code);
  expect(await app.evaluate(async () => (await (await fetch('/api/v1/me')).json()).username)).toBe('eve');
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  expect(await library(doppio.url, dan)).toHaveLength(1);
  expect(line.sent.find((r) => r.method === 'PUT')!.cookie).toBeUndefined();
});

test('the popup says when Doppio has a newer version of the extension', async ({ ext, site, line, dan }) => {
  await connected(ext, line.url, dan);
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/story`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  await expect.poll(() => line.sent.some((r) => r.path === '/doppio-extension.json')).toBe(true);
  expect(await popup.text()).not.toContain('newer version');
  await popup.close();

  const web = mkdtempSync(join(tmpdir(), 'doppio-web-'));
  cpSync(new URL('../dist', import.meta.url), web, { recursive: true });
  writeFileSync(join(web, 'doppio-extension.json'), JSON.stringify({ version: '1.10.0' }));
  const next = await startDoppio({ webDir: web });
  line.to = next.url;
  const again = await ext.pressOn(page);
  await expect.poll(again.text).toContain('Your Doppio has a newer version of this extension.');
  await next.stop();
  rmSync(web, { recursive: true });
});
