import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync(new URL('./tokens.css', import.meta.url), 'utf8');

function block(selector: string): Record<string, string> {
  const start = css.indexOf(selector + ' {');
  const body = css.slice(css.indexOf('{', start) + 1, css.indexOf('}', start));
  return Object.fromEntries([...body.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]));
}

const light = block(':root');
const dark = { ...light, ...block(":root[data-theme='dark']") };
// The OS-dark block must carry the same values as the explicit one.
const osDark = block(":root:not([data-theme='light'])");

function lum(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!;
}
const ratio = (a: string, b: string) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
};

const themes = { light, dark };
const inks = ['yellow', 'green', 'blue', 'pink'];

describe.each(Object.entries(themes))('%s theme contrast', (_name, t) => {
  const c = (k: string) => t[`--${k}`]!;
  it.each([
    ['ink', 'ground'],
    ['ink', 'surface'],
    ['ink', 'raise'],
    ['steel', 'ground'],
    ['steel', 'surface'],
    ['steel', 'raise'],
    ['on-enamel', 'enamel'],
    ['enamel', 'ground'],
    ['enamel', 'surface'],
    ['ink', 'enamel-soft'],
    ['steel', 'enamel-soft'],
  ])('text %s on %s meets AA', (fg, bg) => {
    expect(ratio(c(fg), c(bg))).toBeGreaterThanOrEqual(4.5);
  });

  it.each(inks)('body text on the %s highlight meets AA', (ink) => {
    expect(ratio(c('ink'), c(`ink-${ink}`))).toBeGreaterThanOrEqual(4.5);
  });

  it.each(inks)('the %s highlight is visible against the page', (ink) => {
    expect(ratio(c(`ink-${ink}`), c('ground'))).toBeGreaterThanOrEqual(1.25);
  });

  it('the focus ring is visible against the page', () => {
    expect(ratio(c('focus'), c('ground'))).toBeGreaterThanOrEqual(3);
  });
});

it('the OS dark block repeats the explicit dark theme', () => {
  for (const [k, v] of Object.entries(osDark)) expect(dark[k]).toBe(v);
});
