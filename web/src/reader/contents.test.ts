// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { rangeAt } from './anchor.ts';
import { headingAt, headingsOf } from './contents.ts';

function body(html: string): HTMLElement {
  const el = document.createElement('div');
  el.innerHTML = html;
  return el;
}

const BOOK = '<h2>One</h2><p>First words.</p><h4>A <em>small</em>\n part</h4><p>More.</p><h2><br></h2><h2>Two</h2><p>Last.</p>';

it('lists the headings with their place in the text and how deep they are', () => {
  const el = body(BOOK);
  const headings = headingsOf(el);
  expect(headings.map((h) => [h.text, h.depth])).toEqual([['One', 0], ['A small part', 1], ['Two', 0]]);
  for (const h of headings) expect(el.textContent!.slice(h.start)).toMatch(new RegExp(`^${h.text[0]}`));
});

it('lists none for an article with one or two', () => {
  expect(headingsOf(body('<h2>One</h2><p>Text</p><h2>Two</h2>'))).toEqual([]);
});

it('knows which part a position is in', () => {
  const el = body(`<p>Before.</p>${BOOK}`);
  const headings = headingsOf(el);
  const at = (words: string) => headingAt(headings, el.textContent!.indexOf(words));
  expect([at('Before'), at('One'), at('First'), at('More'), at('Last')]).toEqual([-1, 0, 0, 1, 2]);
});

it('finds a position of the text again in the page', () => {
  const el = body(BOOK);
  const text = el.textContent!;
  for (let i = 0; i < text.length; i++) expect(rangeAt(el, i)!.toString()).toBe(text[i]);
  expect(rangeAt(el, text.length)).toBeNull();
});
