import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const inBlock = (css: string, selector: string): Record<string, string> => {
  const start = css.indexOf('{', css.indexOf(`${selector} {`)) + 1;
  return Object.fromEntries([...css.slice(start, css.indexOf('}', start)).matchAll(/(--[\w-]+):\s*(#\w+)/g)].map((m) => [m[1]!, m[2]!]));
};
const tokens = read('../../src/styles/tokens.css');
const light = inBlock(tokens, ':root');
const dark = inBlock(tokens, ":root[data-theme='dark']");

it('the highlighter has the colors of the app', () => {
  const css = read('./highlighter.css');
  const [own, ownDark] = [inBlock(css, ':host, :root'), inBlock(css.slice(css.indexOf('@media')), ':host, :root')];
  expect(Object.keys(own).length).toBeGreaterThan(10);
  expect(Object.keys(ownDark)).toEqual(Object.keys(own));
  expect(light).toMatchObject(own);
  expect(dark).toMatchObject(ownDark);
});

it('highlights are painted in the inks of the app', () => {
  const css = read('../public/painted.css');
  for (const ink of ['yellow', 'green', 'blue', 'pink'])
    expect(css).toContain(`::highlight(doppio-${ink}) { background-color: light-dark(${light[`--ink-${ink}`]}, ${dark[`--ink-${ink}`]}); color: light-dark(${light['--ink']}, ${dark['--ink']}); }`);
});
