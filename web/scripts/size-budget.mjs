// Fails the build when the JavaScript needed for the first screen outgrows its budget.
// The first screen is the entry module plus everything index.html preloads. Lazy chunks
// (reader, settings, search, highlights, feed) are not counted.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { brotliCompressSync, constants } from 'node:zlib';

const BUDGET = 70 * 1000;
const dist = new URL('../dist/', import.meta.url).pathname;
const html = readFileSync(join(dist, 'index.html'), 'utf8');

const files = new Set();
for (const m of html.matchAll(/<script[^>]*\ssrc="([^"]+\.js)"/g)) files.add(m[1]);
for (const m of html.matchAll(/<link[^>]*rel="modulepreload"[^>]*href="([^"]+)"/g)) files.add(m[1]);
for (const m of html.matchAll(/<link[^>]*href="([^"]+\.js)"[^>]*rel="modulepreload"/g)) files.add(m[1]);

if (!files.size) throw new Error('index.html names no JavaScript that this script recognizes');

let total = 0;
for (const f of [...files].sort()) {
  const bytes = readFileSync(join(dist, f));
  const size = brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length;
  total += size;
  console.log(`${String(size).padStart(7)} B  ${f}`);
}
const kb = (total / 1000).toFixed(1);
console.log(`first screen JavaScript: ${kb} KB brotli, budget ${BUDGET / 1000} KB`);
if (total > BUDGET) {
  console.error(`over budget by ${((total - BUDGET) / 1000).toFixed(1)} KB`);
  process.exit(1);
}
