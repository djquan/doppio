import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Page } from '@playwright/test';
import type { Highlight } from '../src/api/types.ts';
import { readRecoveryFile } from '../src/replica/recovery.ts';
import { authed, invite, setupAdmin, type Account } from './support/api.ts';
import { connect, connected, library, startExtension, type Extension } from './support/extension.ts';
import { highlighterOn } from './support/highlighter.ts';
import { startLine, type Line } from './support/line.ts';
import { expect, signInThroughTheUi, test as base } from './support/test.ts';

const html = (title: string, body: string, head = '') => `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title>${head}</head><body style="max-width: 640px; margin: 80px auto; font: 18px/1.6 serif">${body}</body></html>`;
const filler = (about: string) => `<p>Another paragraph about ${about}, long enough that a reader keeps it, with a comma, and with more words so that it scores like prose does.</p>`;
const PAGES: Record<string, string> = {
  '/kettles': html(
    'Kettles',
    `<nav><a href="/teapots">Teapots</a> and nothing else in this menu</nav>
    <article><h1>Kettles</h1>
      <p>A kettle boils water, and the first one whistled when it was done, which its owner liked very much.</p>
      <p>The second   kettle was
         <em>electric</em>, had <a href="/teapots">a switch for tea</a>, and turned itself off after a while of boiling.</p>
      <button>Share this kettle</button>
      <p>The third one was made of glass, so that everyone could look at the bubbles, and it was never empty for long.</p>
      ${filler('kettles')}
    </article>`,
  ),
  '/teapots': html('Teapots', `<article><h1>Teapots</h1><p>A teapot waits for the kettle, and keeps what it gets warm under a knitted hat for an hour or so.</p>${filler('teapots').repeat(3)}</article>`),
};

PAGES['/strict'] = html('Strict', `<article><h1>Strict</h1><p>This site lets nobody run a script or set a style that it did not send itself.</p><noscript><img src="/cup.jpg" alt="A cup that loads late"></noscript>${filler('strict sites').repeat(3)}</article>`);
PAGES['/emoji'] = html('On wheels', `<article><p>🚲${'a'.repeat(30)} The bridge is open ${'b'.repeat(30)}🚲</p>${filler('cycling')}</article>`);
PAGES['/twice'] = html(
  'Twice',
  `<div style="display: none"><p>The same words twice, but these are hidden.</p></div>
  <article><h1>Twice</h1><p>Here come the same words, first on a morning in May.</p><p>Here come the same
     words, then on an evening in June.</p><details><summary>More</summary><p>A passage that is folded away until someone asks for it.</p></details>${filler('repeating').repeat(3)}</article>`,
);
PAGES['/app'] = html(
  'App',
  `<article id="view"></article>
  <script>
    const show = () => {
      const name = location.pathname === '/app' ? 'first' : 'second';
      document.title = name;
      view.innerHTML = '<h1>The ' + name + ' story</h1><p>This is the ' + name + ' story, and it has words that both stories have.</p>' + ${JSON.stringify(filler('stories').repeat(3))};
    };
    show();
    onpopstate = show;
    window.go = (to) => (history.pushState(null, '', to), show());
    window.typed = [];
    document.addEventListener('keydown', (e) => typed.push(e.key));
  </script>`,
);
PAGES['/loud'] = html('Loud', `<article><h1>Loud</h1><p>This site styles every element there is, and its own zoom is larger too.</p>${filler('loud sites').repeat(3)}</article>`, '<style>* { letter-spacing: 9px !important; text-transform: uppercase !important; line-height: 3 !important; direction: rtl !important } html { zoom: 1.5; font-size: 40px }</style>');
PAGES['/arabic'] = html('عربي', `<article dir="rtl" lang="ar"><h1>القهوة</h1><p>القهوة مشروب يعد من بذور البن المحمصة، وينمو في أكثر من سبعين بلدا، ويحبه الناس في الصباح.</p>${filler('coffee').repeat(3)}</article>`);

/** A book on one page: a megabyte of words, each paragraph with some markup in it. */
const WORDS = 'the kettle was on the stove and nobody in the house had thought of tea until it began to sing'.split(' ');
PAGES['/book'] = html('Book', `<article><h1>Book</h1>${Array.from({ length: 2800 }, (_, i) => `<p>Paragraph ${i} of the book. ${Array.from({ length: 80 }, (_, j) => WORDS[(i * 7 + j * (1 + (i % 5))) % WORDS.length]).join(' ')} <em>and</em> so <a href="#n${i}">on</a>.</p>`).join('\n')}</article>`);

/** It waits for the editor, and then goes for the note in every way a page has. */
PAGES['/hostile'] = html(
  'Hostile',
  `<article><h1>Hostile</h1><p>The third one was made of glass, so that everyone could look at the bubbles.</p>${filler('hostile sites').repeat(3)}</article>
  <script>
    window.seen = [];
    for (const type of ['keydown', 'beforeinput', 'input', 'paste', 'copy']) addEventListener(type, (e) => { e.stopImmediatePropagation(); seen.push([type, e.key ?? e.data]); }, true);
    setInterval(() => {
      if (document.activeElement?.localName !== 'doppio-highlighter') return;
      window.tried = true;
      if (window.length) seen.push(['frame', window[0].document?.body.innerHTML]);
      if (find('4711') || find('4711', false, true, true, false, true, false)) seen.push(['find']);
      document.execCommand('selectAll');
      if (String(getSelection()).includes('4711')) seen.push(['selection']);
      getSelection().removeAllRanges();
      if (document.execCommand('insertText', false, 'The page wrote this') || document.execCommand('delete') || document.execCommand('undo')) seen.push(['command']);
    }, 50);
  </script>`,
);
PAGES['/unseen'] = html('Unseen', `<article><h1>Unseen</h1><p>The third one was made\u{feff}of glass, so that everyone could look at the bubbles.</p>${filler('unseen marks').repeat(3)}</article>`);
PAGES['/sandbox'] = PAGES['/kettles']!;
PAGES['/modal'] = html('Modal', `<article><h1>Modal</h1><p>These words are under the dialog, and can be read when it is closed.</p>${filler('modals').repeat(3)}</article><dialog id="own"><p>The words in this dialog can be read as well as any.</p></dialog><script>own.showModal()</script>`);

const STRICT = "default-src 'none'; style-src 'none'; script-src 'none'; require-trusted-types-for 'script'; trusted-types 'none'";

async function startSite() {
  const server = createServer((req, res) => {
    const path = new URL(req.url!, 'http://site').pathname;
    if (path === '/strict') res.setHeader('content-security-policy', STRICT);
    if (path === '/sandbox') res.setHeader('content-security-policy', 'sandbox allow-scripts allow-modals');
    res.writeHead(200, { 'content-type': 'text/html' }).end(PAGES[path.startsWith('/app') ? '/app' : path] ?? html('Nothing', ''));
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://localhost:${(server.address() as AddressInfo).port}`, stop: () => new Promise<void>((ok) => (server.closeAllConnections(), server.close(() => ok()))) };
}

/** How the extension may reach the site. From the start, or only by a press of its button. */
const test = base.extend<{ allowed: boolean; ext: Extension; site: Awaited<ReturnType<typeof startSite>>; line: Line; dan: Account }>({
  site: async ({}, use) => {
    const site = await startSite();
    await use(site);
    await site.stop();
  },
  line: async ({ doppio }, use) => {
    const line = await startLine(doppio.url);
    await use(line);
    await line.stop();
  },
  dan: async ({ doppio }, use) => use(await setupAdmin(doppio.url, doppio.setupToken)),
  allowed: [false, { option: true }],
  ext: async ({ line, dan, site, allowed }, use) => {
    const ext = await startExtension(line.url, ...(allowed ? [site.url] : []));
    await connected(ext, line.url, dan);
    await use(ext);
    await ext.stop();
  },
});
test.skip(({ isMobile }) => isMobile, 'Chrome on a phone has no extensions');

/** Open a page and press the button on it, and go back to reading. */
async function reading(ext: Extension, url: string) {
  const page = await ext.context.newPage();
  await page.goto(url);
  await press(ext, page);
  return { page, on: await highlighterOn(page) };
}
async function press(ext: Extension, page: Page) {
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Select text on the page to highlight it.');
  await popup.close();
}
const highlights = async (url: string, who: Account) => ((await authed(url, who).get('/highlights')).highlights as Highlight[]).reverse();
/** Whether the browser asks before this page goes away. It then goes. */
async function asksWhenLeft(page: Page, url: string): Promise<boolean> {
  let asked = false;
  page.once('dialog', (dialog) => {
    asked = dialog.type() === 'beforeunload';
    void dialog.accept();
  });
  await page.goto(url);
  return asked;
}
const ID = (n: number) => `01900000-0000-7000-8000-${String(n).padStart(12, '0')}`;

test('words that are highlighted on a page are at the same place in Doppio, and painted again the next time', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('whistled when it was done');
  await on.press('button', 'Highlight green');
  await expect.poll(on.painted).toEqual({ green: ['whistled when it was done'] });
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const [made] = await highlights(doppio.url, dan);
  expect(made).toMatchObject({ quote: 'whistled when it was done', color: 'green', note: '', tags: [] });
  await expect.poll(on.barIsOpen).toBe(false);
  expect(await page.evaluate(() => getSelection()!.isCollapsed)).toBe(true);

  const app = await ext.context.newPage();
  await signInThroughTheUi(app, doppio, 'dan');
  await app.goto(`${doppio.url}/#/read/${made!.document_id}`);
  await expect(app.locator('mark[data-ink="green"]')).toHaveText('whistled when it was done');

  await page.bringToFront();
  await page.reload();
  expect(await on.painted()).toEqual({});
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ green: ['whistled when it was done'] });
});

test('a highlight goes over paragraphs, links and emphasis, and leaves out what is not text', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('second', 'third one');
  await on.press('button', 'Highlight yellow');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, !!h.anchor])).toEqual([
    ['second kettle was electric, had a switch for tea, and turned itself off after a while of boiling. The third one', true],
  ]);
  const app = await ext.context.newPage();
  await signInThroughTheUi(app, doppio, 'dan');
  await app.goto(`${doppio.url}/#/read/${(await highlights(doppio.url, dan))[0]!.document_id}`);
  await expect(app.locator('mark[data-ink="yellow"]').first()).toHaveText(/^second\s+kettle was/);
  await expect(app.locator('mark[data-ink="yellow"]').last()).toHaveText('The third one');
  await page.bringToFront();
  await page.reload();
  await press(ext, page);
  await expect.poll(async () => (await on.painted()).yellow?.[0]).toMatch(/^second\s+kettle was[^]*The third one$/);
});

test('a highlight syncs from a page even when its surrounding text cuts through emoji', async ({ ext, doppio, site, dan }) => {
  const { on } = await reading(ext, `${site.url}/emoji`);
  await on.select('The bridge is open');
  await on.press('button', 'Highlight yellow');
  await expect.poll(() => highlights(doppio.url, dan)).toMatchObject([{ quote: 'The bridge is open', anchor: { prefix: 'a'.repeat(30) + ' ', suffix: ' ' + 'b'.repeat(30) } }]);
});

test('words that a page has twice are highlighted where they were selected', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/twice`);
  await on.select('words, then');
  for (let i = 0; i < ', then'.length; i++) await page.keyboard.press('Shift+ArrowLeft');
  await on.press('button', 'Highlight blue');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.anchor?.suffix.startsWith(', then')])).toEqual([['words', true]]);
});

test('a mark that nobody sees does not keep words from their place', async ({ ext, doppio, site, dan }) => {
  const { on } = await reading(ext, `${site.url}/unseen`);
  await on.select('third one was made', 'of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => !!h.anchor)).toEqual([true]);
  await expect.poll(on.painted).toEqual({ green: ['third one was made\u{feff}of glass'] });
});

test('what is highlighted while the list is on its way stays', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const lists = () => line.sent.filter((r) => r.method === 'GET' && r.path.startsWith('/api/v1/highlights')).length;
  await expect.poll(lists).toBe(1);
  line.lag = 1500;
  await ext.besideThe(page, 'void doppioHighlighter.start()');
  await expect.poll(lists).toBe(2);
  line.lag = 0;
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await page.waitForTimeout(2000);
  expect(await on.painted()).toEqual({ green: ['made of glass'] });
});

test('highlights that Doppio has are painted at their own place, also when it is folded away', async ({ ext, doppio, site, dan }) => {
  const page = await ext.context.newPage();
  await page.goto(`${site.url}/twice`);
  const on = await highlighterOn(page);
  await press(ext, page);
  const [doc] = await library(doppio.url, dan);
  const api = authed(doppio.url, dan);
  const at = { content_id: 0, start: 0, end: 0 };
  await api.put(`/highlights/${ID(1)}`, { document_id: doc.id, quote: 'the same words', anchor: { ...at, prefix: '', suffix: ', then on an' }, color: 'blue', at: 1 });
  await api.put(`/highlights/${ID(2)}`, { document_id: doc.id, quote: 'folded away', color: 'pink', at: 2 });
  await api.put(`/highlights/${ID(3)}`, { document_id: doc.id, quote: 'not on this page at all', color: 'green', at: 3 });
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ blue: ['the same\n     words'], pink: ['folded away'] });
  await on.clickOn('More');
  await on.clickOn('folded away');
  expect(await on.text('blockquote')).toBe('');
  expect(await on.says()).toContain('folded away');
});

test('a highlight gets another ink and a note, opens in Doppio, and is deleted', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight yellow');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await on.clickOn('made of glass');
  expect((await on.see('radio', 'yellow')).checked).toBe(true);
  expect((await on.see('radio', 'yellow')).focused).toBe(true);
  await on.press('radio', 'blue');
  await expect.poll(on.painted).toEqual({ blue: ['made of glass'] });
  await on.press('textbox', 'Note');
  await page.keyboard.type('Like the one at home');
  await page.keyboard.press('Escape');
  await expect.poll(on.editorIsOpen).toBe(false);
  await expect.poll(async () => (await highlights(doppio.url, dan)).map(({ color, note }) => ({ color, note }))).toEqual([{ color: 'blue', note: 'Like the one at home' }]);

  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toBe('Like the one at home');
  const opened = ext.context.waitForEvent('page');
  await on.press('button', 'Open in Doppio');
  const [made] = await highlights(doppio.url, dan);
  await expect.poll(async () => (await opened).url()).toMatch(new RegExp(`/#/(login|read/${made!.document_id}\\?h=${made!.id})$`));
  await page.bringToFront();
  await on.press('button', 'Delete');
  await expect.poll(on.painted).toEqual({});
  await expect.poll(() => highlights(doppio.url, dan)).toEqual([]);
  expect(await on.editorIsOpen()).toBe(false);
});

test('Note highlights and opens the editor at once, and what is typed there is not for the page', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/app`);
  line.delay = 700;
  await on.select('words that both');
  await on.press('button', 'Note');
  expect((await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('Typed before the highlight was stored');
  await on.press('button', 'Done');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.note])).toEqual([['words that both', 'Typed before the highlight was stored']]);
  expect(await page.evaluate(() => (window as any).typed)).toEqual([]);
});

test('a note that was changed elsewhere meanwhile keeps both texts', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await on.see('textbox', 'Note');
  await page.keyboard.type('Mine');
  const [made] = await highlights(doppio.url, dan);
  await authed(doppio.url, dan).patch(`/highlights/${made!.id}`, { note: 'Theirs', at: Date.now() });
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('Theirs\n\nMine');
  await expect.poll(on.says).toContain('This note was also changed elsewhere. Both texts are kept.');
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toBe('Theirs\n\nMine');
});

test('a note outlives the deletion of its highlight elsewhere, and a color does not', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const api = authed(doppio.url, dan);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await api.del(`/highlights/${(await highlights(doppio.url, dan))[0]!.id}`);
  await page.keyboard.type('Worth keeping');
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.note])).toEqual([['made of glass', 'Worth keeping']]);

  await api.del(`/highlights/${(await highlights(doppio.url, dan))[0]!.id}`);
  await on.clickOn('made of glass');
  await on.press('radio', 'pink');
  await expect.poll(on.says).toContain('This highlight was deleted in Doppio.');
  await expect.poll(on.painted).toEqual({});
  expect(await highlights(doppio.url, dan)).toEqual([]);
});

test('a long note in any script is stored', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await on.see('textbox', 'Note');
  const long = '釜'.repeat(19_990);
  await page.keyboard.insertText(long);
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]?.note.length).toBe(19_990);
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.keyboard.insertText('much too long');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('A note can have at most 20,000 characters.');
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toHaveLength(20_003);
});

test('after an update of the extension it says so, and the button starts the new one', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await ext.reload();
  await on.select('made of glass');
  await expect.poll(on.says).toContain('The extension was updated. Press the Doppio button in the toolbar to highlight this page again.');
  expect(await on.barIsOpen()).toBe(false);
  await press(ext, page);
  await expect.poll(on.says).not.toContain('The extension was updated');
  await on.select('look at the bubbles');
  await on.press('button', 'Highlight blue');
  await expect.poll(on.painted).toEqual({ blue: ['look at the bubbles'] });
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['look at the bubbles']);
  expect(await page.locator('doppio-highlighter').count()).toBe(1);
});

test('the script from before an update leaves the page to the new one', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await ext.reload();
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await on.select('look at the bubbles');
  await on.see('toolbar', 'Highlight the selection');
  await page.evaluate(() => document.querySelector('p')!.append(' And more.'));
  await page.waitForTimeout(600);
  expect(await on.painted()).toEqual({ green: ['made of glass'] });
  expect(await page.locator('doppio-highlighter').count()).toBe(1);
  expect(await on.says()).not.toContain('updated');
  expect(await asksWhenLeft(page, `${site.url}/teapots`)).toBe(false);
});

test('an update retries the note and keeps the cut-off editor available for copying', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  line.state = 'down';
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Copy me');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('The change is not saved.');
  line.state = 'up';
  await ext.reload();
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['Copy me']);
  await press(ext, page);
  await expect.poll(on.says).toContain('The change is not saved. The extension was updated before that. Copy what you want to keep, and highlight it again.');
  await on.press('button', 'Show it');
  expect((await on.see('textbox', 'Note')).value).toBe('Copy me');
  await page.keyboard.press('Escape');
  await expect.poll(() => page.locator('doppio-highlighter').count()).toBe(1);
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value, 'the new one shows what Doppio has').toBe('Copy me');
});

test.describe('the shortcut', () => {
  test.use({ allowed: true });

  test('without a connection it opens the popup, which says what to do', async ({ ext, site }) => {
    const options = await ext.context.newPage();
    await options.goto(ext.options);
    await options.getByRole('button', { name: 'Disconnect' }).click();
    await expect(options.getByLabel('API token')).toBeVisible();
    const page = await ext.context.newPage();
    await page.goto(`${site.url}/kettles`);
    await ext.shortcutOn(page);
    const popup = await ext.popup();
    await expect.poll(popup.text).toContain('Connect to your Doppio');
  });

  test('it saves the page and highlights the selection, and pressed again it opens the note', async ({ ext, doppio, site, line, dan }) => {
    const page = await ext.context.newPage();
    await page.goto(`${site.url}/kettles`);
    const on = await highlighterOn(page);
    await on.select('made of glass');
    expect(await on.barIsOpen()).toBe(false);
    line.delay = 500;
    await ext.shortcutOn(page);
    await expect.poll(on.painted).toEqual({ yellow: ['made of glass'] });
    expect(await library(doppio.url, dan), 'painted before the page is saved').toEqual([]);
    await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, !!h.anchor])).toEqual([['made of glass', true]]);
    expect(await library(doppio.url, dan)).toHaveLength(1);
    expect(line.sent.filter((r) => r.path.startsWith('/api/v1/documents/')), 'the page was sent once').toHaveLength(1);

    await ext.shortcutOn(page);
    expect((await on.see('textbox', 'Note')).focused).toBe(true);
    await page.keyboard.press('Escape');
    await on.select('look at the bubbles');
    await ext.shortcutOn(page);
    await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['made of glass', 'look at the bubbles']);
  });

  test('a page that could not be saved is saved with the next try, and the words are not lost', async ({ ext, doppio, site, line, dan }) => {
    const page = await ext.context.newPage();
    await page.goto(`${site.url}/kettles`);
    const on = await highlighterOn(page);
    line.state = 'down';
    await on.select('made of glass');
    await ext.shortcutOn(page);
    await expect.poll(on.says).toContain('The highlight is not saved. Doppio does not answer.');
    line.state = 'up';
    await on.press('button', 'Try again');
    await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, !!h.anchor])).toEqual([['made of glass', true]]);
    await expect.poll(on.painted).toEqual({ yellow: ['made of glass'] });
  });

  test('closing an unsaved page offline keeps the shortcut selection and its link', async ({ ext, doppio, site, line, dan }) => {
    const page = await ext.context.newPage();
    await page.goto(`${site.url}/kettles`);
    const on = await highlighterOn(page);
    line.state = 'down';
    await on.select('made of glass');
    await ext.shortcutOn(page);
    await expect.poll(on.says).toContain('Kept in this browser');
    await page.close();
    expect(await library(doppio.url, dan)).toEqual([]);
    line.state = 'up';
    await ext.reload();
    await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['made of glass']);
    expect((await library(doppio.url, dan)).map((doc) => doc.url)).toEqual([`${site.url}/kettles`]);
  });

  test('without a selection it says what to do', async ({ ext, site }) => {
    const page = await ext.context.newPage();
    await page.goto(`${site.url}/kettles`);
    await ext.shortcutOn(page);
    const on = await highlighterOn(page);
    await expect.poll(on.says).toContain('Select the words to highlight first.');
  });
});

test('it works on a site that forbids scripts, styles and markup from text', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/strict`);
  await expect(page.evaluate(() => (document.body.innerHTML = 'x'))).rejects.toThrow('TrustedHTML');
  expect(line.sent.find((r) => r.method === 'PUT')!.body, 'a picture that is only in a noscript').toMatch(/<noscript><img[^>]*A cup that loads late/);
  await on.select('nobody run a script');
  const bar = await on.box('toolbar');
  expect(bar.width, 'the bar has its own style').toBeGreaterThan(250);
  expect(bar.height).toBeLessThan(70);
  await on.press('button', 'Highlight pink');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, !!h.anchor])).toEqual([['nobody run a script', true]]);
  await on.clickOn('nobody run a script');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Good');
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('Good');
});

test('an app that goes to another address is another page, and nothing lands in the wrong document', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/app`);
  await on.select('words that both');
  await on.press('button', 'Note');
  await page.keyboard.type('For the first');
  await page.evaluate(() => (window as any).go('/app/second'));
  await expect.poll(on.says).toContain('This is another page now. Press the Doppio button in the toolbar to highlight it.');
  expect(await on.editorIsOpen()).toBe(false);
  expect(await on.painted()).toEqual({});
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['For the first']);
  await on.select('words that both');
  await page.waitForTimeout(400);
  expect(await on.barIsOpen()).toBe(false);

  await press(ext, page);
  await on.select('the second story');
  await on.press('button', 'Highlight blue');
  const docs = Object.fromEntries((await library(doppio.url, dan)).map((d) => [d.id, new URL(d.url).pathname]));
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [docs[h.document_id], h.quote])).toEqual([
    ['/app', 'words that both'],
    ['/app/second', 'the second story'],
  ]);
  await page.goBack();
  await expect.poll(on.says).toContain('This is another page now.');
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ yellow: ['words that both'] });
});

test('a page that comes back from the history still has its own document', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await page.evaluate(() => ((window as any).same = true));
  await page.goto(`${site.url}/teapots`);
  await press(ext, page);
  await page.goBack({ waitUntil: 'commit' });
  expect(await page.evaluate(() => (window as any).same), 'it was kept and not loaded again').toBe(true);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const [made] = await highlights(doppio.url, dan);
  expect((await library(doppio.url, dan)).find((d) => d.id === made!.document_id).url).toBe(`${site.url}/kettles`);
});

test('a highlight that is not saved says so, and trying again makes one', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.state = 'down';
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.says).toContain('The highlight is not saved. Doppio does not answer.');
  expect(await on.painted()).toEqual({ green: ['made of glass'], unsaved: ['made of glass'] });
  line.state = 'deaf';
  await on.press('button', 'Try again');
  await expect.poll(() => highlights(doppio.url, dan), 'it arrived, but the answer was lost').toHaveLength(1);
  await expect.poll(on.says).toContain('The highlight is not saved. Doppio does not answer.');
  line.state = 'up';
  await on.press('button', 'Try again');
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  expect(await on.find('button', 'Try again')).toBeUndefined();
  expect(await highlights(doppio.url, dan)).toHaveLength(1);
  void page;
});

test('with a read-only token it says what is wrong, and nothing is lost when that is mended', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const { secret } = await authed(doppio.url, dan).post('/tokens', { name: 'assistant', read_only: true });
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  const use = (token: string) => options.evaluate((connection) => (globalThis as any).chrome.storage.local.set({ connection }), { server: line.url, token, username: 'dan' });
  await use(secret);
  await page.bringToFront();
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.says).toContain('The highlight is not saved. The extension has a read-only token. Connect it with one that has full access');
  expect(await highlights(doppio.url, dan)).toEqual([]);
  await use(dan.token);
  await on.press('button', 'Try again');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['made of glass']);
});

test('a note that could not be stored is still in the editor, and the browser asks before it is lost', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  line.state = 'down';
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Do not lose this');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('The change is not saved. Doppio does not answer.');
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toBe('Do not lose this');
  await page.keyboard.press('Escape');
  // Closing the editor tries once more, and that has to fail before the line is mended.
  let sent = -1;
  await expect.poll(() => sent === (sent = line.sent.length), { intervals: [500] }).toBe(true);

  const asked = page.waitForEvent('dialog');
  const leaving = page.goto(`${site.url}/teapots`).catch(() => {});
  const dialog = await asked;
  expect(dialog.type()).toBe('beforeunload');
  await dialog.dismiss();
  await leaving;
  line.state = 'up';
  await on.press('button', 'Try again');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('Do not lose this');
  await page.goto(`${site.url}/teapots`);
});

test('a note that is being typed is stored when its page goes away', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await page.keyboard.type('In a hurry');
  await page.close({ runBeforeUnload: false });
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('In a hurry');
});

test('two tabs highlight their own documents', async ({ ext, doppio, site, dan }) => {
  const one = await reading(ext, `${site.url}/kettles`);
  const two = await reading(ext, `${site.url}/teapots`);
  await one.page.bringToFront();
  await one.on.select('made of glass');
  await one.on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await two.page.bringToFront();
  await two.on.select('a knitted hat');
  await two.on.press('button', 'Highlight blue');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(2);
  const docs = Object.fromEntries((await library(doppio.url, dan)).map((d) => [d.id, d.title]));
  expect((await highlights(doppio.url, dan)).map((h) => [docs[h.document_id], h.quote])).toEqual([
    ['Kettles', 'made of glass'],
    ['Teapots', 'a knitted hat'],
  ]);
});

test('it stops when asked, when the page is removed, and when the extension is disconnected', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const highlight = async () => {
    await on.select('made of glass');
    await on.press('button', 'Highlight green');
    await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  };
  const isOff = async () => {
    await expect.poll(on.painted).toEqual({});
    await on.select('look at the bubbles');
    await page.waitForTimeout(400);
    expect(await on.barIsOpen()).toBe(false);
  };
  await highlight();
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await on.select('look at the bubbles');
  await on.press('button', 'Stop highlighting on this page');
  await expect.poll(on.says).toContain('Highlighting is off on this page.');
  await isOff();
  expect(await highlights(doppio.url, dan), 'they stay in Doppio').toHaveLength(1);

  await press(ext, page);
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await authed(doppio.url, dan).del(`/documents/${(await library(doppio.url, dan))[0].id}`);
  const popup = await ext.pressOn(page);
  await expect.poll(popup.text).toContain('Saved');
  await expect.poll(on.painted, 'they went with the page').toEqual({});
  await popup.press('Remove');
  await expect.poll(popup.text).toContain('Removed');
  await popup.close();
  await isOff();

  await press(ext, page);
  await highlight();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await options.getByRole('button', { name: 'Disconnect' }).click();
  await expect(options.getByLabel('Address of your Doppio')).toBeFocused();
  await page.bringToFront();
  await isOff();
});

test('highlights stay when the page draws itself anew, and come when their words do', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  await page.evaluate(() => {
    const p = [...document.querySelectorAll('p')].find((p) => p.textContent!.includes('made of glass'))!;
    p.replaceWith(Object.assign(document.createElement('p'), { textContent: p.textContent }));
  });
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await page.evaluate(() => document.querySelector('article')!.prepend('Words that came later. '));
  const text = await page.evaluate(() => {
    const p = [...document.querySelectorAll('p')].find((p) => p.textContent!.includes('made of glass'))!;
    const was = p.textContent!;
    p.textContent = '';
    return was;
  });
  await expect.poll(on.painted).toEqual({});
  await page.evaluate((was) => (document.querySelector('article')!.append(was)), text);
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await on.clickOn('made of glass');
  await on.see('dialog', 'Edit highlight');
});

test('words that are not in the copy that Doppio has are kept, and it says so', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('nothing else in this menu');
  await on.press('button', 'Highlight yellow');
  await expect.poll(on.says).toContain('Kept in Doppio, but its copy of this page does not have these words.');
  expect((await highlights(doppio.url, dan)).map((h) => [h.quote, h.anchor])).toEqual([['nothing else in this menu', null]]);
  await page.mouse.click(5, 5);
  await expect.poll(on.says).not.toContain('Kept in Doppio');
  expect(await on.painted()).toEqual({ yellow: ['nothing else in this menu'] });
});

test('a page cannot press the buttons, or say what only the popup may', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await page.evaluate(() => {
    const host = document.querySelector('doppio-highlighter')!;
    if (host.shadowRoot) throw new Error('the page can look inside');
    const p = [...document.querySelectorAll('p')].find((p) => p.textContent!.includes('made of glass'))!;
    const range = [...(CSS.highlights as unknown as Map<string, Set<Range>>).get('doppio-green')!][0]!;
    const { left, top } = range.getBoundingClientRect();
    p.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: left + 5, clientY: top + 5 }));
  });
  await page.waitForTimeout(300);
  expect(await on.editorIsOpen()).toBe(false);

  const say = (message: string) => ext.besideThe(page, `chrome.runtime.sendMessage(${message})`);
  const [doc] = await library(doppio.url, dan);
  expect(await say(`{ kind: 'remove', document: '${doc.id}' }`)).toMatchObject({ ok: false });
  expect(await say(`{ kind: 'highlight', address: '${site.url}/teapots', id: '${ID(5)}', quote: 'x', prefix: '', suffix: '', color: 'pink', at: 1 }`)).toMatchObject({ ok: false, why: 'no-page' });
  expect(await ext.besideThe(page, `chrome.storage.local.get(null).then(() => 'read', () => 'refused')`)).toBe('refused');
  const list = await say(`{ kind: 'list', address: location.href }`);
  expect(list.highlights).toHaveLength(1);
  expect(JSON.stringify(list)).not.toMatch(new RegExp(`${doc.id}|${dan.token}|127\\.0\\.0\\.1`));
  expect(await library(doppio.url, dan)).toHaveLength(1);
  expect(await highlights(doppio.url, dan)).toHaveLength(1);
});

test('it works from the keyboard, with a selection made there too', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const { left, firstY } = await on.placeOf('made of glass');
  await page.mouse.dblclick(left + 3, firstY);
  await on.see('toolbar', 'Highlight the selection');
  await page.keyboard.press('Escape');
  await expect.poll(on.barIsOpen).toBe(false);
  for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowRight');
  await on.press('button', 'Highlight blue');
  await expect.poll(on.painted).toEqual({ blue: ['made of'] });

  await on.clickOn('made');
  await expect.poll(async () => (await on.see('radio', 'blue')).focused).toBe(true);
  await page.keyboard.press('ArrowRight');
  await expect.poll(async () => (await on.see('radio', 'pink')).checked).toBe(true);
  await page.keyboard.press('Tab');
  expect((await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('Keys');
  for (const name of ['Open in Doppio', 'Delete', 'Done']) {
    await page.keyboard.press('Tab');
    expect((await on.see('button', name)).focused, name).toBe(true);
  }
  await page.keyboard.press('Enter');
  await expect.poll(on.editorIsOpen).toBe(false);
  await expect.poll(async () => (await highlights(doppio.url, dan)).map(({ color, note }) => ({ color, note }))).toEqual([{ color: 'pink', note: 'Keys' }]);
});

test('the bar and the editor are in view, wherever the words are and however small the window is', async ({ ext, site }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const inView = async (role: string, name: string) => {
    const [box, size] = [await on.box(role, name), await page.evaluate(() => ({ w: document.documentElement.clientWidth, h: innerHeight }))];
    expect(box.left, `${name} left`).toBeGreaterThanOrEqual(0);
    expect(box.top, `${name} top`).toBeGreaterThanOrEqual(0);
    expect(box.right, `${name} right`).toBeLessThanOrEqual(size.w);
    expect(box.bottom, `${name} bottom`).toBeLessThanOrEqual(size.h);
    return box;
  };
  for (const [width, height] of [[1280, 800], [320, 480], [640, 260]] as const) {
    await page.setViewportSize({ width, height });
    for (const [from, to] of [['A kettle boils'], ['liked very much.'], ['A kettle boils', 'for long.']] as const) {
      await page.evaluate(() => scrollTo(0, 0));
      await on.select(from, to ?? from);
      await inView('toolbar', 'Highlight the selection');
      await page.evaluate(() => scrollBy(0, 60));
      await page.waitForTimeout(100);
      if (await on.barIsOpen()) await inView('toolbar', 'Highlight the selection');
    }
    await on.press('button', 'Note');
    await inView('dialog', 'Edit highlight');
    await on.press('button', 'Delete');
    await expect.poll(on.editorIsOpen).toBe(false);
  }
});

test('it works with text that runs from right to left', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/arabic`);
  const { left, right, firstY } = await on.placeOf('من بذور البن');
  await page.mouse.move(right - 0.5, firstY);
  await page.mouse.down();
  await page.mouse.move(left - 1, firstY, { steps: 5 });
  await page.mouse.up();
  await on.press('button', 'Highlight green');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, !!h.anchor])).toEqual([['من بذور البن', true]]);
  await on.clickOn('من بذور البن');
  await on.see('dialog', 'Edit highlight');
});

test('the page does not decide how it looks', async ({ ext, site }) => {
  const calm = await reading(ext, `${site.url}/kettles`);
  await calm.on.select('made of glass');
  const usual = await calm.on.box('toolbar');
  const { on } = await reading(ext, `${site.url}/loud`);
  await on.select('every element');
  const bar = await on.box('toolbar');
  const words = await on.placeOf('every element');
  expect([bar.width, bar.height]).toEqual([usual.width, usual.height]);
  expect(bar.bottom).toBeLessThan(words.top);
  expect(bar.bottom).toBeGreaterThan(words.top - 20);
  expect(Math.abs((bar.left + bar.right - words.left - words.right) / 2)).toBeLessThan(5);
});

test('another account does not get the highlights of a page that is open from before', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('whistled when it was done');
  await on.press('button', 'Highlight pink');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const eve = await invite(doppio.url, dan, 'eve');
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await options.evaluate((connection) => (globalThis as any).chrome.storage.local.set({ connection }), { server: line.url, token: eve.token, username: 'eve' });
  await page.bringToFront();
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.says).toContain('The highlight is not saved. Press the Doppio button in the toolbar, and then try again.');
  await on.clickOn('whistled when it was done');
  await on.press('button', 'Delete');
  await expect.poll(on.says).toContain('2 changes are not saved. Press the Doppio button in the toolbar, and then try again.');
  expect((await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['whistled when it was done']);
  expect(await highlights(doppio.url, eve)).toEqual([]);
});

test('a hundred highlights on a page with a megabyte of text do not hold it up', async ({ ext, doppio, site, dan }) => {
  test.setTimeout(120_000);
  const { page, on } = await reading(ext, `${site.url}/book`);
  expect(await page.evaluate(() => document.body.textContent!.length)).toBeGreaterThan(1_000_000);
  const [doc] = await library(doppio.url, dan);
  const api = authed(doppio.url, dan);
  for (let i = 0; i < 100; i++) await api.put(`/highlights/${ID(i)}`, { document_id: doc.id, quote: `Paragraph ${i * 24} of the book.`, color: 'green', at: i });

  /** The longest time that the page could not answer while this went on. */
  const longest = async (doing: () => Promise<unknown>) => {
    await page.evaluate(() => {
      const w = window as any;
      w.gap = 0;
      w.beating = true;
      let last = performance.now();
      const beat = new MessageChannel();
      beat.port1.onmessage = () => {
        const now = performance.now();
        w.gap = Math.max(w.gap, now - last);
        last = now;
        if (w.beating) beat.port2.postMessage(0);
      };
      beat.port2.postMessage(0);
    });
    await doing();
    return page.evaluate(() => (((window as any).beating = false), Math.round((window as any).gap)));
  };
  const times = {
    nothing: await longest(() => page.waitForTimeout(500)),
    painting: await longest(async () => {
      await ext.besideThe(page, 'doppioHighlighter.start()');
      expect((await on.painted()).green).toHaveLength(100);
    }),
    highlighting: await longest(async () => {
      await on.select('Paragraph 3 of the book');
      await ext.besideThe(page, `doppioHighlighter.obey('shortcut')`);
      await expect.poll(on.painted).toHaveProperty('yellow');
    }),
    looking: await longest(async () => {
      await page.evaluate(() => {
        const p = document.querySelectorAll('p')[24]!;
        p.replaceWith(p.cloneNode(true));
      });
      expect((await on.painted()).green).toContain('');
      await expect.poll(async () => (await on.painted()).green?.filter((words) => words.startsWith('Paragraph')).length).toBe(100);
    }),
  };
  console.log('longest pause in ms', times);
  expect(Math.max(...Object.values(times))).toBeLessThan(1000);
});

test('the browser asks before a highlight or a change that is on its way is left behind', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.lag = 5000;
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  expect(await asksWhenLeft(page, `${site.url}/kettles`), 'a highlight').toBe(true);

  line.lag = 0;
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  line.lag = 5000;
  await on.clickOn('made of glass');
  await on.press('radio', 'pink');
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.color).toBe('pink');
  expect(await asksWhenLeft(page, `${site.url}/kettles`), 'a color').toBe(true);

  line.lag = 0;
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ pink: ['made of glass'] });
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Half a no');
  expect(await asksWhenLeft(page, `${site.url}/kettles`), 'a note that is being typed').toBe(true);

  await press(ext, page);
  await expect.poll(on.painted).toEqual({ pink: ['made of glass'] });
  expect(await asksWhenLeft(page, `${site.url}/kettles`), 'nothing').toBe(false);
});

test('a save that takes long shows that before it fails, and a normal one does not', async ({ ext, site, line }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.lag = 700;
  await on.select('whistled when it was done');
  await on.press('button', 'Highlight blue');
  await page.waitForTimeout(500);
  expect(await on.painted()).toEqual({ blue: ['whistled when it was done'] });
  await page.waitForTimeout(700);

  line.lag = 5000;
  await on.select('made of glass');
  const began = Date.now();
  await on.press('button', 'Highlight green');
  await expect.poll(on.painted).toEqual({ blue: ['whistled when it was done'], green: ['made of glass'], unsaved: ['made of glass'] });
  expect(Date.now() - began).toBeLessThan(4000);
  expect(await on.says()).toContain('Not saved yet.');
  await expect.poll(on.painted, { timeout: 10_000 }).toEqual({ blue: ['whistled when it was done'], green: ['made of glass'] });
  expect(await on.find('button', 'Try again')).toBeUndefined();
});

test('a page can neither read a note nor write in it', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/hostile`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const [made] = await highlights(doppio.url, dan);
  await authed(doppio.url, dan).patch(`/highlights/${made!.id}`, { note: 'Secret 4711', at: Date.now() });
  await press(ext, page);
  await expect.poll(async () => (await ext.besideThe(page, `chrome.runtime.sendMessage({ kind: 'list', address: location.href })`)).highlights[0].note).toBe('Secret 4711');
  await page.waitForTimeout(300);
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.waitForTimeout(400);
  await page.keyboard.press('End');
  await page.keyboard.type(', mine');
  await page.waitForTimeout(400);
  expect((await on.see('textbox', 'Note')).value).toBe('Secret 4711, mine');
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('Secret 4711, mine');
  expect(await page.evaluate(() => [(window as any).tried, (window as any).seen])).toEqual([true, []]);
});

test('cut, paste, undo and an input method work in the note, and their Escape does not close it', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  const value = async () => (await on.see('textbox', 'Note')).value;
  await expect.poll(async () => (await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('Tea');
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('ControlOrMeta+x');
  await expect.poll(value).toBe('');
  await page.keyboard.press('ControlOrMeta+v');
  await page.keyboard.press('ControlOrMeta+v');
  await expect.poll(value).toBe('TeaTea');
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(value).toBe('Tea');
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Input.imeSetComposition', { text: 'ちゃ', selectionStart: 2, selectionEnd: 2 });
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  expect(await on.editorIsOpen()).toBe(true);
  await cdp.send('Input.insertText', { text: '茶' });
  await expect.poll(value).toBe('Tea茶');
  await page.keyboard.press('Escape');
  await expect.poll(on.editorIsOpen).toBe(false);
  await expect.poll(async () => (await highlights(doppio.url, dan))[0]!.note).toBe('Tea茶');
});

test('where a site gives the note no place of its own, it is not shown', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/sandbox`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await expect.poll(on.says).toContain('This site does not let a note be written here. You can write it in Doppio.');
  expect(await on.find('textbox', 'Note')).toBeUndefined();
  await on.press('radio', 'pink');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.color)).toEqual(['pink']);
  await page.keyboard.press('Escape');
  await expect.poll(on.editorIsOpen).toBe(false);
});

test('a deletion that fails says so, and is tried again', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  line.state = 'down';
  await on.clickOn('made of glass');
  await on.press('button', 'Delete');
  await expect.poll(on.says).toContain('The highlight is not deleted. Doppio does not answer.');
  expect(await on.painted()).toEqual({ unsaved: ['made of glass'] });
  line.state = 'up';
  await press(ext, page);
  await page.waitForTimeout(400);
  expect(await on.painted(), 'the list does not bring it back').toEqual({ unsaved: ['made of glass'] });
  await on.press('button', 'Try again');
  await expect.poll(() => highlights(doppio.url, dan)).toEqual([]);
  await expect.poll(on.painted).toEqual({});

  // Its answer was lost, so nobody knows that it is there.
  line.state = 'deaf';
  await on.select('whistled when it was done');
  await on.press('button', 'Highlight pink');
  await expect.poll(on.says).toContain('The highlight is not saved.');
  line.state = 'down';
  await on.clickOn('whistled');
  await on.press('button', 'Delete');
  await expect.poll(on.says).toContain('The highlight is not deleted.');
  expect(await highlights(doppio.url, dan)).toHaveLength(1);
  expect(await asksWhenLeft(page, `${site.url}/kettles`)).toBe(true);
});

test('a highlight that is deleted while it is being saved does not come back', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await page.waitForTimeout(300);
  line.delay = 1500;
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.painted).toEqual({ green: ['made of glass'] });
  await expect.poll(() => line.sent.some((r) => r.method === 'PUT' && r.path.includes('/highlights/'))).toBe(true);
  line.delay = 0;
  await on.clickOn('made of glass');
  await on.press('button', 'Delete');
  await page.waitForTimeout(2500);
  expect(line.sent.filter((r) => r.path.includes('/highlights/')).map((r) => r.method)).toEqual(['PUT', 'DELETE']);
  expect(await highlights(doppio.url, dan)).toEqual([]);
  expect(await on.painted()).toEqual({});
});

test('a highlight that is deleted while the list is on its way stays away', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const lists = () => line.sent.filter((r) => r.method === 'GET' && r.path.startsWith('/api/v1/highlights')).length;
  const before = lists();
  line.lag = 2000;
  await ext.besideThe(page, 'void doppioHighlighter.start()');
  await expect.poll(lists).toBe(before + 1);
  await page.waitForTimeout(200);
  line.lag = 0;
  await on.clickOn('made of glass');
  await on.press('button', 'Delete');
  await expect.poll(() => highlights(doppio.url, dan)).toEqual([]);
  await page.waitForTimeout(2500);
  expect(await on.painted()).toEqual({});
});

test('after a lost answer and a deletion in Doppio, only what was typed since comes back', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  const api = authed(doppio.url, dan);
  const lost = async (words: string, note = '') => {
    line.state = 'deaf';
    await on.select(words);
    await on.press('button', note ? 'Note' : 'Highlight green');
    if (note) {
      await expect.poll(async () => (await on.see('textbox', 'Note')).focused).toBe(true);
      await page.keyboard.type(note);
      await page.keyboard.press('Escape');
    }
    await expect.poll(on.says).toContain('The highlight is not saved.');
    let sent = -1;
    await expect.poll(() => sent === (sent = line.sent.length), { intervals: [600] }).toBe(true);
    line.state = 'up';
    const [made] = await highlights(doppio.url, dan);
    await api.del(`/highlights/${made!.id}`);
    return made!.id;
  };
  await lost('made of glass');
  await on.press('button', 'Try again');
  await expect.poll(on.says).toContain('This highlight was deleted in Doppio.');
  expect(await highlights(doppio.url, dan)).toEqual([]);
  expect(await on.painted()).toEqual({});

  const id = await lost('whistled when it was done', 'Worth keeping');
  await on.press('button', 'Try again');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.note])).toEqual([['whistled when it was done', 'Worth keeping']]);
  expect((await highlights(doppio.url, dan))[0]!.id).not.toBe(id);
  await expect.poll(async () => (await on.painted()).unsaved).toBeUndefined();
});

test('a note is not lost with its highlight when the color was changed too', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  line.state = 'down';
  await on.clickOn('made of glass');
  await on.press('radio', 'pink');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Typed after the color');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('The change is not saved.');
  let sent = -1;
  await expect.poll(() => sent === (sent = line.sent.length), { intervals: [600] }).toBe(true);
  const [made] = await highlights(doppio.url, dan);
  await authed(doppio.url, dan).del(`/highlights/${made!.id}`);
  line.state = 'up';
  await on.press('button', 'Try again');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.color, h.note])).toEqual([['pink', 'Typed after the color']]);
});

test('a page that throws the editor out loses no note, and the bar still comes', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await expect.poll(async () => (await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('Typed so far');
  await page.evaluate(() => document.querySelector('doppio-highlighter')!.remove());
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['Typed so far']);
  await on.select('whistled when it was done');
  await on.press('button', 'Highlight blue');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(2);
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toBe('Typed so far');
});

test('a page that moves or hides the open editor loses no note, and the bar still comes', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/modal`);
  await on.select('words in this dialog');
  await on.press('button', 'Note');
  await expect.poll(async () => (await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('Moved');
  await page.evaluate(() => document.querySelector('dialog')!.append(document.querySelector('doppio-highlighter')!));
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['Moved']);
  await on.clickOn('words in this dialog');
  await on.press('textbox', 'Note');
  await page.keyboard.press('End');
  await page.keyboard.type(' and hidden');
  await page.evaluate(() => (document.querySelector('dialog') as HTMLDialogElement).close());
  await on.select('words are under the dialog');
  await on.press('button', 'Highlight blue');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note).sort()).toEqual(['', 'Moved and hidden']);
});

test('it works in a modal dialog of the page, and outside when that is closed', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/modal`);
  await on.select('words in this dialog');
  await on.press('button', 'Note');
  await expect.poll(async () => (await on.see('textbox', 'Note')).focused).toBe(true);
  await page.keyboard.type('In there');
  await page.keyboard.press('Escape');
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.note])).toEqual([['words in this dialog', 'In there']]);
  expect(await page.evaluate(() => (document.querySelector('dialog') as HTMLDialogElement).open), 'the Escape was for the editor').toBe(true);
  await page.evaluate(() => (document.querySelector('dialog') as HTMLDialogElement).close());
  await on.select('words are under the dialog');
  await on.press('button', 'Highlight blue');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(2);
});

test('a selection that the page makes does not bring the bar', async ({ ext, site }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await page.evaluate(() =>
    addEventListener('click', () => {
      const text = [...document.querySelectorAll('p')].find((p) => p.textContent!.includes('made of glass'))!.firstChild!;
      getSelection()!.setBaseAndExtent(text, 0, text, 20);
    }),
  );
  await on.clickOn('made of glass');
  await page.waitForTimeout(600);
  expect(await page.evaluate(() => getSelection()!.isCollapsed)).toBe(false);
  expect(await on.barIsOpen()).toBe(false);
  await page.keyboard.press('Shift+ArrowRight');
  await expect.poll(on.barIsOpen).toBe(true);
});

test('the inks can be told apart when the system forces its colors', async ({ ext, site }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await page.emulateMedia({ forcedColors: 'active' });
  await on.select('made of glass');
  await page.waitForTimeout(400);
  const look = async (role: string, names: string[]) => {
    const seen = new Set<string>();
    for (const name of names) {
      const { left, top, width, height } = await on.box(role, name);
      seen.add((await page.screenshot({ clip: { x: left + width / 2 - 4, y: top + height / 2 - 4, width: 8, height: 8 } })).toString('base64'));
    }
    return seen.size;
  };
  expect(await look('button', ['yellow', 'green', 'blue', 'pink'].map((ink) => `Highlight ${ink}`))).toBe(4);
  await on.press('button', 'Note');
  await on.see('dialog', 'Edit highlight');
  expect(await look('radio', ['yellow', 'green', 'blue', 'pink'])).toBe(4);
});

test('pressing the button again shows what was changed elsewhere', async ({ ext, doppio, site, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  const [made] = await highlights(doppio.url, dan);
  await authed(doppio.url, dan).patch(`/highlights/${made!.id}`, { color: 'pink', note: 'From my phone', at: Date.now() + 1000 });
  await press(ext, page);
  await expect.poll(on.painted).toEqual({ pink: ['made of glass'] });
  await on.clickOn('made of glass');
  expect((await on.see('textbox', 'Note')).value).toBe('From my phone');
});

test('large Chrome recovery downloads preserve every pending edit and leave the queue alone', async ({ ext, site, line }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.state = 'down';
  await on.select('made of glass');
  await on.press('button', 'Note');
  await on.see('textbox', 'Note');
  await page.keyboard.type('First');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('Kept in this browser');
  await page.close();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await expect(options.getByText('1 highlight change waiting to send.')).toBeVisible();
  // Seed a large queue using the actual edit saved by this extension.
  await options.evaluate(async () => {
    const storage = chrome.storage.local;
    const key = (await storage.getKeys()).find((name) => name.startsWith('highlight '))!;
    const item = (await storage.get(key))[key] as { edit: { slot: string } };
    const prefix = key.slice(0, -item.edit.slot.length);
    const notes = Array.from({ length: 68 }, (_, i) => {
      const slot = crypto.randomUUID();
      const edit = { ...item.edit, slot, id: crypto.randomUUID(), note: i + '🌊'.repeat(19_500) };
      return [prefix + slot, { ...item, edit }];
    });
    await storage.set(Object.fromEntries(notes));
  });
  const count = options.getByText('69 highlight changes waiting to send.');
  await expect(count).toBeVisible();
  await options.getByRole('button', { name: 'Download pending changes' }).click();
  const notes = [];
  for (const n of [1, 2]) {
    const file = options.waitForEvent('download');
    await options.getByRole('button', { name: `Download part ${n} of 2` }).click();
    const saved = await file;
    expect(saved.suggestedFilename()).toBe(`pending-highlights-part-${n}-of-2.json`);
    const parsed = await readRecoveryFile(new Blob([new Uint8Array(await readFile(await saved.path()))]));
    if ('problem' in parsed) throw new Error(parsed.problem);
    expect(parsed.fromExtension).toBe(true);
    notes.push(...parsed.copies.map((copy) => copy.note.split('🌊', 1)[0]));
  }
  expect(notes.sort()).toEqual(['First', ...Array.from({ length: 68 }, (_, i) => String(i))].sort());
  await options.reload();
  await expect(count).toBeVisible();
});

test('a note made offline survives closing its tab and reloading the extension', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.state = 'down';
  await on.select('made of glass');
  await on.press('button', 'Note');
  await on.see('textbox', 'Note');
  await page.keyboard.type('Saved in the train');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('Kept in this browser');
  await page.close();
  await ext.reload();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await expect(options.getByText('1 highlight change waiting to send.')).toBeVisible();
  expect(await highlights(doppio.url, dan)).toEqual([]);
  const file = options.waitForEvent('download');
  await options.getByRole('button', { name: 'Download pending changes' }).click();
  const path = await (await file).path();
  expect(JSON.parse(await readFile(path, 'utf8'))).toEqual([
    { quote: 'made of glass', color: 'yellow', note: 'Saved in the train' },
  ]);
  const app = await ext.context.newPage();
  await signInThroughTheUi(app, doppio, dan.username);
  await app.goto(`${doppio.url}/#/settings/account`);
  await app.getByLabel('Recovery file').setInputFiles(path);
  await expect(app.getByText(/Chrome may still send your changes/)).toBeVisible();
  await app.getByRole('button', { name: 'Keep on this device' }).click();
  await expect(app.getByText('Added 1 local copy.')).toBeVisible();
  expect(await highlights(doppio.url, dan)).toEqual([]);
  await options.bringToFront();
  line.state = 'up';
  await options.getByRole('button', { name: 'Retry now' }).click();
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => [h.quote, h.note])).toEqual([['made of glass', 'Saved in the train']]);
  await expect(options.getByText('1 highlight change waiting to send.')).toHaveCount(0);
  await app.bringToFront();
  const [sent] = await highlights(doppio.url, dan);
  await app.goto(`${doppio.url}/#/read/${sent!.document_id}`);
  await expect(app.locator('mark[data-ink="yellow"]')).toHaveText('made of glass');
  await app.locator('.reader').getByRole('button', { name: 'More actions' }).click();
  await app.getByRole('button', { name: 'Recovered highlights', exact: true }).click();
  await expect(app.getByText('Already in this article')).toBeVisible();
  await expect(app.getByRole('button', { name: 'Restore to this article' })).toHaveCount(0);
});

test('deleting a highlight during replay cannot discard the later offline note', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.state = 'deaf';
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.says).toContain('Kept in this browser');
  const [first] = await highlights(doppio.url, dan);
  expect(first!.note).toBe('');
  line.state = 'down';
  await on.clickOn('made of glass');
  await on.press('textbox', 'Note');
  await page.keyboard.type('Written later');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('Kept in this browser');
  await page.close();

  const options = await ext.context.newPage();
  await options.goto(ext.options);
  const retry = options.getByRole('button', { name: 'Retry now' });
  const sent = line.sent.length;
  line.state = 'up';
  // Delete on the server after it answered the repeated PUT, before Chrome can send the note.
  line.beforeReply = async (method, path) => {
    if (method === 'PUT' && path.endsWith(first!.id)) await authed(doppio.url, dan).del(`/highlights/${first!.id}`);
  };
  await retry.click();
  const replay = () => line.sent.slice(sent).filter((r) => r.path.endsWith(first!.id)).map((r) => r.method);
  await expect.poll(replay).toEqual(['PUT', 'PATCH']);
  await expect(retry).toBeVisible();
  expect(await highlights(doppio.url, dan)).toEqual([]);
  const file = options.waitForEvent('download');
  await options.getByRole('button', { name: 'Download pending changes' }).click();
  expect(JSON.parse(await readFile(await (await file).path(), 'utf8'))).toEqual([
    { quote: 'made of glass', color: 'green', note: 'Written later' },
  ]);
  line.beforeReply = async () => {};
  await retry.click();
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['Written later']);
  await expect(options.getByText(/waiting to send/)).toHaveCount(0);
});

test('only the original account receives a queued change after disconnecting and reconnecting', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  line.state = 'down';
  await on.select('made of glass');
  await on.press('button', 'Highlight green');
  await expect.poll(on.says).toContain('Kept in this browser');
  await page.close();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await expect(options.getByText('1 highlight change waiting to send.')).toBeVisible();
  expect(await options.evaluate(async () => {
    const pending = (await chrome.storage.local.getKeys()).filter((name) => name.startsWith('highlight '));
    const value = JSON.stringify(await chrome.storage.local.get(pending[0]!));
    return pending.length === 1 && !value.includes('dpt_') && !value.includes('kettles') && !value.includes('token');
  })).toBe(true);
  await options.getByRole('button', { name: 'Disconnect' }).click();
  await expect(options.getByLabel('API token')).toBeVisible();
  line.state = 'up';
  const eve = await invite(doppio.url, dan, 'eve');
  const other = await connect(ext, line.url, eve.token);
  await expect(other.getByText('Connected as eve')).toBeVisible();
  await expect(other.getByText(/waiting to send/)).toHaveCount(0);
  expect(await highlights(doppio.url, eve)).toEqual([]);
  expect(await highlights(doppio.url, dan)).toEqual([]);
  await other.getByRole('button', { name: 'Disconnect' }).click();
  await expect(other.getByLabel('API token')).toBeVisible();
  await connected(ext, line.url, dan);
  await expect.poll(async () => (await highlights(doppio.url, dan)).map((h) => h.quote)).toEqual(['made of glass']);
  expect(await highlights(doppio.url, eve)).toEqual([]);
});

test('replaying a lost reply after the tab closes keeps both contributions exactly once', async ({ ext, doppio, site, line, dan }) => {
  const { page, on } = await reading(ext, `${site.url}/kettles`);
  await on.select('made of glass');
  await on.press('button', 'Note');
  await on.see('textbox', 'Note');
  await expect.poll(() => highlights(doppio.url, dan)).toHaveLength(1);
  line.state = 'deaf';
  await page.keyboard.type('On the train');
  await page.keyboard.press('Escape');
  await expect.poll(on.says).toContain('Kept in this browser');
  await page.close();
  const [first] = await highlights(doppio.url, dan);
  expect(first!.note).toBe('On the train');
  await authed(doppio.url, dan).patch(`/highlights/${first!.id}`, { note: 'At home', note_was: '', at: Date.now() });
  line.state = 'up';
  await ext.reload();
  const options = await ext.context.newPage();
  await options.goto(ext.options);
  await expect.poll(() => options.evaluate(async () => (await chrome.storage.local.getKeys()).filter((key) => key.startsWith('highlight ')))).toEqual([]);
  expect((await highlights(doppio.url, dan)).map((h) => h.note)).toEqual(['On the train\n\nAt home']);
});
