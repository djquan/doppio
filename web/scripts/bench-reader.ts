/** Time opening saved articles in the built app. Run after the web build and cargo build --bins. */
import assert from 'node:assert/strict';
import { chromium, devices, type Page } from '@playwright/test';
import { authed, setupAdmin } from '../e2e/support/api.ts';
import { startDoppio, type RunningServer } from '../e2e/support/server.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi } from '../e2e/support/test.ts';
import { launchOptions } from '../playwright.config.ts';
import { uuidv7 } from '../src/lib/uuid.ts';

const BUDGET = 50;
const SAMPLES = 40;
const WARMUPS = 2;
const cases = [
  { name: 'short', paragraphs: 22, marks: 0 },
  { name: 'short marked', paragraphs: 22, marks: 6 },
  { name: 'long', paragraphs: 220, marks: 0 },
  { name: 'long marked', paragraphs: 220, marks: 60 },
];

async function seed(server: RunningServer) {
  const reader = await setupAdmin(server.url, server.setupToken, 'reader');
  const api = authed(server.url, reader);
  const articles = [];
  for (const item of cases) {
    const id = uuidv7();
    const quotes = Array.from({ length: item.paragraphs }, (_, i) => `The signal at stop ${i} on the ${item.name} route was green.`);
    const paragraphs = quotes.map((quote) =>
      `<p>${quote} Only one train would pass this evening. The station has two clocks, one on the lower platform and the other where the line runs along the embankment. At dusk the little lights go on.</p>`,
    );
    const html = `<article><h1>A test journey</h1>${paragraphs.join('')}</article>`;
    await api.put(`/documents/${id}`, { url: `https://example.test/${id}`, html, at: Date.now() });
    await api.patch(`/documents/${id}`, { seen: true, at: Date.now() });
    const marked = quotes.filter((_, i) => i % 3 === 0).slice(0, item.marks);
    for (const quote of marked) {
      const mark = await api.put(`/highlights/${uuidv7()}`, { document_id: id, quote, at: Date.now() });
      assert(mark.anchor, 'the server placed the highlight');
    }
    articles.push({ ...item, id, first: quotes[0]!, last: quotes.at(-1)!, marked });
  }
  return articles;
}

type Article = Awaited<ReturnType<typeof seed>>[number];

async function open(page: Page, article: Article) {
  await page.evaluate(() => { location.hash = '#/inbox'; });
  const link = page.locator(`.row[data-id="${article.id}"] a.open`);
  await link.waitFor();
  await page.locator('.body').waitFor({ state: 'hidden' });
  await page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done())));
  });
  // Keep the timer in the page so the Playwright connection is outside the measured interval.
  return link.evaluate((element: HTMLAnchorElement, item) => new Promise<number>((done, fail) => {
    const observer = new MutationObserver(() => {
      const body = document.querySelector('.body');
      const paragraphs = body?.querySelectorAll('p');
      if (!body || paragraphs?.length !== item.paragraphs) return;
      const marks = body.querySelectorAll('mark[data-hid]');
      if (marks.length !== item.marks || !body.getBoundingClientRect().height) return;
      const elapsed = performance.now() - start;
      clearTimeout(timeout);
      observer.disconnect();
      if (!paragraphs[0]?.textContent.startsWith(item.first) || !paragraphs[item.paragraphs - 1]?.textContent.startsWith(item.last)
        || item.marked.some((quote, i) => marks[i]?.textContent !== quote)) {
        fail(new Error(`Wrong article or misplaced highlights in ${item.name}`));
      } else {
        done(elapsed);
      }
    });
    const timeout = setTimeout(() => {
      observer.disconnect();
      fail(new Error(`Timed out opening ${item.name} with ${item.marks} highlights`));
    }, 5000);
    observer.observe(document.body, { subtree: true, childList: true });
    const start = performance.now();
    element.click();
  }), article);
}

async function measure(page: Page, server: RunningServer, articles: Article[], view: string) {
  const errors: Error[] = [];
  page.on('pageerror', (error) => errors.push(error));
  page.setDefaultTimeout(15_000);
  await signInThroughTheUi(page, server, 'reader');
  await page.waitForFunction(async () => !!(await navigator.serviceWorker.getRegistration())?.active);
  await installApp(page);
  await expect.poll(() => bodiesStored(page), { timeout: 15_000 }).toBe(articles.length);
  await page.context().setOffline(true);
  await page.reload();
  const samples = articles.map((): number[] => []);
  for (let round = 0; round < WARMUPS + SAMPLES; round++) {
    for (let i = 0; i < articles.length; i++) {
      const index = (round + i) % articles.length;
      const elapsed = await open(page, articles[index]!);
      if (round >= WARMUPS) samples[index]!.push(elapsed);
    }
  }
  assert.deepEqual(errors, []);
  await page.close();
  for (const [i, times] of samples.entries()) {
    times.sort((a, b) => a - b);
    const percentile = (p: number) => times[Math.ceil(p * times.length) - 1]!;
    const p95 = percentile(0.95);
    console.log(`${view} ${articles[i]!.name}: n=${times.length} p50 ${percentile(0.5).toFixed(2)} ms p95 ${p95.toFixed(2)} ms ${p95 > BUDGET ? 'OVER' : 'ok'}`);
    if (p95 > BUDGET) process.exitCode = 1;
  }
}

const server = await startDoppio();
try {
  const articles = await seed(server);
  const browser = await chromium.launch(launchOptions);
  try {
    console.log(`Chromium ${browser.version()}, offline click to layout, p95 budget ${BUDGET} ms, ${WARMUPS} warmups`);
    await measure(await browser.newPage({ viewport: { width: 1280, height: 800 } }), server, articles, 'desktop');
    await measure(await browser.newPage({ ...devices['Pixel 7'], viewport: { width: 390, height: 844 } }), server, articles, 'phone');
  } finally {
    await browser.close();
  }
} finally {
  await server.stop();
}
