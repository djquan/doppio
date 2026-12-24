import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Browser } from '@playwright/test';
import type { KindleHighlight, SyncKindleBookRequest } from '../../src/api/types.ts';
import { authed, type Account } from './api.ts';

interface Shelved {
  asin: string;
  title: string;
  author: string;
  paint: string;
  at: number;
  highlights: Partial<KindleHighlight>[];
}

const DAY = 86_400_000;

/** Made up, like everything that stands for a person's library in this repository. */
export const BOOKS: Shelved[] = [
  {
    asin: 'B0HARBOR01',
    title: 'The Harbor Clock: A History of Keeping Time by Water, Wind and Bell',
    author: 'Ingrid Vale',
    paint: 'linear-gradient(160deg, #1d3f5c, #6fa3b8)',
    at: Date.now() - 3 * DAY,
    highlights: [
      { offset: 310, position: 3, quote: 'A town without a clock is not a town without time. It only has to agree on it out loud.', note: 'Good opening for the talk.', color: 'yellow' },
      { offset: 4210, position: 28, quote: 'The bell was rung by whoever stood nearest, and so the hour belonged to nobody.', color: 'blue' },
      { offset: 4240, position: 28, quote: '“Late,” she said, “is a word for people with roofs.”', color: 'pink' },
      { offset: 61000, position: 407, note: 'Compare with the chapter on tides. The argument is the same one, turned around.' },
      { offset: 455000, position: 3034, quote: 'What we call precision is mostly a promise that someone else is looking at the same dial. The harbor masters knew this long before the railways did, and they wrote it down in the margins of their logs, next to the price of rope.', color: 'green', truncated: true },
    ],
  },
  {
    asin: 'B0SMALLG02',
    title: 'Small Gears',
    author: 'Tomas Reyn',
    paint: 'linear-gradient(160deg, #7a2f1d, #e0a458)',
    at: Date.now() - 40 * DAY,
    highlights: [
      { offset: 90, position: 1, quote: 'Every machine is a list of things that someone refused to do twice.', color: 'yellow' },
      { offset: 9100, position: 61, quote: 'Oil is patience, sold by the can.', color: 'green' },
    ],
  },
];

/** Serves a cover for each book, drawn by the browser. */
export async function startCovers(browser: Browser) {
  const page = await browser.newPage({ viewport: { width: 320, height: 480 } });
  const covers = new Map<string, Buffer>();
  for (const { asin, title, paint } of BOOKS) {
    await page.setContent(`<body style="margin:0;height:480px;box-sizing:border-box;padding:40px 28px;background:${paint};color:#fff;font:700 34px/1.15 serif">${title.split(':')[0]}</body>`);
    covers.set(`/${asin}.png`, await page.screenshot());
  }
  await page.close();
  const server = createServer((req, res) => {
    const cover = covers.get(req.url!);
    res.writeHead(cover ? 200 : 404, { 'content-type': 'image/png' }).end(cover);
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  return { url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, stop: () => new Promise<void>((ok) => (server.closeAllConnections(), server.close(() => ok()))) };
}

/** What the extension sends for a book. */
export const reported = ({ title, author, at, highlights }: Shelved, cover_url: string): SyncKindleBookRequest => ({
  title,
  author,
  cover_url,
  marker: null,
  at,
  highlights: highlights.map((h) => ({ external_id: `${h.offset}:x`, offset: 0, quote: '', truncated: false, note: '', color: null, position: null, ...h })),
});

export async function addBooks(server: string, who: Account, covers: string) {
  for (const book of BOOKS) await authed(server, who).put(`/kindle/books/${book.asin}`, reported(book, `${covers}/${book.asin}.png`));
}
