// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import {
  anchorFor,
  clearMarks,
  layoutMargin,
  paintMarks,
  resolveSpan,
  segmentsFor,
  spanOfRange,
  textNodesOf,
} from './anchor.ts';
import { mulberry32 } from '../sync/testing/harness.ts';

function body(html: string): HTMLElement {
  const el = document.createElement('div');
  el.innerHTML = html;
  document.body.append(el);
  return el;
}

function rangeOver(el: Element, start: number, end: number): Range {
  const nodes = textNodesOf(el);
  const range = document.createRange();
  let at = 0;
  let set = 0;
  for (const n of nodes) {
    const next = at + n.data.length;
    if (!set && start <= next) {
      range.setStart(n, start - at);
      set = 1;
    }
    if (set && end <= next) {
      range.setEnd(n, end - at);
      break;
    }
    at = next;
  }
  return range;
}

describe('spanOfRange', () => {
  it('counts UTF-16 units across inline elements', () => {
    const el = body('<p>Hello <em>wor</em>ld, again.</p>');
    const r = rangeOver(el, 3, 9);
    expect(r.toString()).toBe('lo wor');
    expect(spanOfRange(el, r)).toEqual({ start: 3, end: 9 });
  });

  it('counts an emoji as two units', () => {
    const el = body('<p>a\u{1F600}b <b>cd</b></p>');
    const r = rangeOver(el, 3, 6);
    expect(el.textContent!.slice(3, 6)).toBe(r.toString());
    expect(spanOfRange(el, r)).toEqual({ start: 3, end: 6 });
  });

  it('trims whitespace off the ends and refuses an empty selection', () => {
    const el = body('<p>  hi there  </p>');
    expect(spanOfRange(el, rangeOver(el, 0, 12))).toEqual({ start: 2, end: 10 });
    expect(spanOfRange(el, rangeOver(el, 0, 2))).toBeNull();
  });

  it('ignores a range that leaves the container', () => {
    const el = body('<p>one</p>');
    const other = body('<p>two</p>');
    const r = document.createRange();
    r.setStart(textNodesOf(el)[0]!, 0);
    r.setEnd(textNodesOf(other)[0]!, 2);
    expect(spanOfRange(el, r)).toBeNull();
  });
});

describe('resolveSpan', () => {
  const text = 'The cat sat. The cat ran. The cat slept.';
  it('uses the stored offsets when they still match', () => {
    const { quote, anchor } = anchorFor(text, { start: 13, end: 20 }, 1);
    expect(resolveSpan(text, { quote, anchor }, 1)).toEqual({ start: 13, end: 20 });
  });
  it('finds the right copy of a repeated quote by its context after the text moved', () => {
    const { quote, anchor } = anchorFor(text, { start: 26, end: 33 }, 1);
    const moved = 'New intro. ' + text;
    const got = resolveSpan(moved, { quote, anchor }, 2)!;
    expect(moved.slice(got.start, got.end)).toBe('The cat');
    expect(got.start).toBe(26 + 11);
  });
  it('keeps to its own place when the same words come earlier with other whitespace', () => {
    const anchor = { content_id: 1, start: 9, end: 16, prefix: 'cat ran. ', suffix: ' sat.' };
    expect(resolveSpan('the cat. the\ncat sat.', { quote: 'the cat', anchor }, 1)).toEqual({ start: 9, end: 16 });
  });
  it('matches across changed whitespace', () => {
    expect(resolveSpan('one   two\nthree', { quote: 'one two three', anchor: null }, 1)).toEqual({ start: 0, end: 15 });
  });
  it('gives up when the words are gone', () => {
    expect(resolveSpan(text, { quote: 'a dog barked', anchor: null }, 1)).toBeNull();
  });
});

describe('segmentsFor', () => {
  it('splits a span over three text nodes', () => {
    expect(segmentsFor([5, 4, 6], { start: 3, end: 11 })).toEqual([
      { node: 0, from: 3, to: 5 },
      { node: 1, from: 0, to: 4 },
      { node: 2, from: 0, to: 2 },
    ]);
  });
});

describe('paintMarks', () => {
  it('wraps a highlight that crosses elements without changing the text, and removes cleanly', () => {
    const el = body('<p>Alpha <em>beta gamma</em> delta</p><p>Epsilon</p>');
    const text = el.textContent;
    paintMarks(el, [{ id: 'a', start: 3, end: 15, color: 'yellow' }]);
    expect(el.textContent).toBe(text);
    const marks = [...el.querySelectorAll('mark[data-hid="a"]')];
    expect(marks.length).toBeGreaterThan(1);
    expect(marks.map((m) => m.textContent).join('')).toBe(text!.slice(3, 15));
    expect(marks.filter((m) => (m as HTMLElement).tabIndex === 0)).toHaveLength(1);
    clearMarks(el);
    expect(el.querySelectorAll('mark').length).toBe(0);
    expect(el.innerHTML).toBe('<p>Alpha <em>beta gamma</em> delta</p><p>Epsilon</p>');
  });

  it('keeps overlapping highlights separately addressable', () => {
    const el = body('<p>one two three four</p>');
    paintMarks(el, [
      { id: 'a', start: 0, end: 7, color: 'yellow' },
      { id: 'b', start: 4, end: 13, color: 'pink' },
    ]);
    const text = (id: string) => [...el.querySelectorAll(`mark[data-hid="${id}"]`)].map((m) => m.textContent).join('');
    expect(text('a')).toBe('one two');
    expect(text('b')).toBe('two three');
    expect(el.textContent).toBe('one two three four');
  });

  it('survives random documents, highlights and repaints', () => {
    for (let seed = 1; seed <= 60; seed++) {
      const rng = mulberry32(seed);
      const words = ['alpha', 'be\u{1F600}ta', ' ', 'gam ma', '\n', 'delta', 'ép'];
      const make = (depth: number): string => {
        let s = '';
        for (let i = 0; i < 1 + Math.floor(rng() * 4); i++) {
          const r = rng();
          if (r < 0.5 || depth > 2) s += words[Math.floor(rng() * words.length)];
          else {
            const tag = ['em', 'b', 'span', 'a'][Math.floor(rng() * 4)];
            s += `<${tag}>${make(depth + 1)}</${tag}>`;
          }
        }
        return s;
      };
      const el = body(`<p>${make(0)}</p><p>${make(0)}</p>`);
      const text = el.textContent!;
      if (text.length < 4) continue;
      for (let round = 0; round < 3; round++) {
        const ps = Array.from({ length: 1 + Math.floor(rng() * 4) }, (_, i) => {
          const a = Math.floor(rng() * text.length);
          const b = Math.min(text.length, a + 1 + Math.floor(rng() * 12));
          return { id: `h${i}`, start: a, end: b, color: 'green' as const };
        });
        paintMarks(el, ps);
        expect(el.textContent).toBe(text);
        for (const p of ps) {
          const joined = [...el.querySelectorAll(`mark[data-hid="${p.id}"]`)].map((m) => m.textContent).join('');
          expect(joined).toBe(text.slice(p.start, p.end));
        }
      }
      clearMarks(el);
      expect(el.textContent).toBe(text);
      expect(el.querySelectorAll('mark').length).toBe(0);
    }
  });
});

describe('layoutMargin', () => {
  it('pushes notes down so none overlap, keeping order', () => {
    const got = layoutMargin(
      [
        { id: 'a', top: 10, height: 50 },
        { id: 'b', top: 20, height: 30 },
        { id: 'c', top: 200, height: 30 },
      ],
      8,
    );
    expect(got.get('a')).toBe(10);
    expect(got.get('b')).toBe(68);
    expect(got.get('c')).toBe(200);
  });
});
