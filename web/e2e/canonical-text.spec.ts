import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { expect, test } from '@playwright/test';

const dir = resolve(import.meta.dirname, '../../crates/doppio-ingest/tests/fixtures/bodies');
const names = readdirSync(dir).filter((f) => f.endsWith('.html')).map((f) => f.slice(0, -5));

test.describe('the browser agrees with the server about the canonical text', () => {
  for (const name of names) {
    test(name, async ({ page }) => {
      const html = readFileSync(join(dir, `${name}.html`), 'utf8');
      const text = readFileSync(join(dir, `${name}.txt`), 'utf8');
      await page.setContent('<!doctype html><div id="x"></div>');
      const got = await page.evaluate((h) => {
        const el = document.getElementById('x')!;
        el.innerHTML = h;
        return el.textContent;
      }, html);
      expect(got).toBe(text);
    });
  }
});
