// Renders the PNG icons from the two SVGs with the installed Chrome.
import { chromium } from '@playwright/test';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const pub = new URL('../public/', import.meta.url).pathname;
const targets = [
  ['icon.svg', 'icon-192.png', 192],
  ['icon.svg', 'icon-512.png', 512],
  ['icon.svg', 'icon-180.png', 180],
  ['icon-maskable.svg', 'icon-maskable-512.png', 512],
];

const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/usr/bin/google-chrome' });
for (const [src, out, size] of targets) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  const svg = readFileSync(join(pub, src), 'utf8');
  await page.setContent(`<style>html,body{margin:0;background:transparent}svg{display:block;width:${size}px;height:${size}px}</style>${svg}`);
  writeFileSync(join(pub, out), await page.screenshot({ omitBackground: true }));
  await page.close();
}
await browser.close();
