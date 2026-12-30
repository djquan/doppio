// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import {
  anchorFor,
  blockOf,
  blockSpan,
  blocksOf,
  clearMarks,
  layoutMargin,
  offsetInBlock,
  paintMarks,
  spanOfRange,
  spansOf,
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

describe('anchorFor', () => {
  it('keeps whole characters within the 32 UTF-16 units on either side', () => {
    for (const n of [30, 31]) {
      const side = 'a'.repeat(n);
      const text = `🚲${side}🌳${side}🚲`;
      const { quote, anchor } = anchorFor(text, { start: n + 2, end: n + 4 }, 1);
      expect(quote).toBe('🌳');
      expect(anchor.prefix).toBe(n === 30 ? '🚲' + side : side);
      expect(anchor.suffix).toBe(n === 30 ? side + '🚲' : side);
    }
  });
});

describe('paintMarks', () => {
  it('keeps the entire selection when its last mark disappears', () => {
    const el = body('<p>🚲 <em>one</em> two</p>');
    paintMarks(el, [{ id: 'a', start: 3, end: 6, color: 'yellow' }]);
    const selection = document.getSelection()!;
    selection.selectAllChildren(el);
    paintMarks(el, []);
    expect(selection.toString()).toBe('🚲 one two');
    expect(el.querySelector('mark')).toBeNull();
    selection.removeAllRanges();
  });

  it('leaves focus and selection outside the article alone', () => {
    const el = body('<p>one two</p>');
    const other = body('<button>elsewhere</button>');
    const button = other.querySelector('button')!;
    button.focus();
    const selection = document.getSelection()!;
    selection.selectAllChildren(button);
    paintMarks(el, [{ id: 'a', start: 4, end: 7, color: 'yellow' }]);
    expect(selection.toString()).toBe('elsewhere');
    expect(document.activeElement).toBe(button);
    selection.removeAllRanges();
  });

  it('recolors all parts of a highlight in place but redraws a moved one', () => {
    const el = body('<p>one <em>two</em> three</p>');
    const first = { id: 'a', start: 0, end: 7, color: 'pink' } as const;
    const blue = { ...first, color: 'blue' } as const;
    paintMarks(el, [first]);
    const parts = [...el.querySelectorAll('mark')];
    expect(parts).toHaveLength(2);
    paintMarks(el, [blue], [first]);
    expect(el.querySelector('mark')).toBe(parts[0]);
    expect(parts.map((m) => m.dataset.ink)).toEqual(['blue', 'blue']);
    paintMarks(el, [{ ...blue, start: 8, end: 13 }], [blue]);
    expect(el.querySelector('mark')?.textContent).toBe('three');
    expect(el.textContent).toBe('one two three');
  });

  it('removes the last mark when there is nothing left to paint', () => {
    const el = body('<p>one two three</p>');
    paintMarks(el, [{ id: 'a', start: 4, end: 7, color: 'yellow' }]);
    expect(el.querySelector('mark')?.textContent).toBe('two');
    paintMarks(el, []);
    expect(el.innerHTML).toBe('<p>one two three</p>');
  });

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

  /** The marks as nested brackets, each with its id, and a star on the one that takes the focus. */
  const drawn = (html: string, ...spans: [id: string, start: number, end: number][]) => {
    const el = body(html);
    paintMarks(el, spans.map(([id, start, end]) => ({ id, start, end, color: 'yellow' })));
    const show = (n: Node): string => {
      const inside = [...n.childNodes].map(show).join('');
      if (n instanceof Text) return n.data;
      return n instanceof HTMLElement && n.dataset.hid ? `${n.dataset.hid}${n.tabIndex === 0 ? '*' : ''}[${inside}]` : inside;
    };
    return show(el);
  };

  it('puts the highlight that starts later around the one it overlaps, and splits the earlier one', () => {
    expect(drawn('<p>one two three four</p>', ['a', 0, 7], ['b', 4, 13])).toBe('a*[one ]b*[a[two] three] four');
    expect(drawn('<p>one <em>two</em> three</p>', ['a', 0, 5], ['b', 4, 9])).toBe('a*[one ]b*[a[t]wo]b[ t]hree');
  });

  it('keeps a highlight inside another, on the same words and at the same start apart', () => {
    expect(drawn('<p>one two three four</p>', ['a', 0, 18], ['b', 4, 7])).toBe('a*[one ]b*[a[two]]a[ three four]');
    expect(drawn('<p>one two three</p>', ['a', 0, 7], ['b', 0, 13], ['c', 0, 3])).toBe('c*[a*[b*[one]]]a[b[ two]]b[ three]');
    expect(drawn('<p>one two</p>', ['a', 4, 7], ['b', 4, 7])).toBe('one a*[b*[two]]');
  });

  it('passes over a highlight that lies outside the text', () => {
    expect(drawn('<p>one</p>', ['a', 3, 5], ['b', 9, 12], ['c', 0, 3])).toBe('c*[one]');
    expect(drawn('', ['a', 0, 3])).toBe('');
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

describe('the block around a node', () => {
  const el = body('<h2>Title</h2><ul><li>One <b>bold</b></li><li><p> Two </p></li></ul><p> </p>loose');

  it('is the innermost one, with its words as a span of the text', () => {
    expect(blockOf(el, el.querySelector('b')!.firstChild)).toBe(el.querySelector('li'));
    expect(blockOf(el, el.querySelector('li p'))).toBe(el.querySelector('li p'));
    const { start, end } = blockSpan(el, el.querySelector('li p'))!;
    expect(el.textContent!.slice(start, end)).toBe('Two');
  });

  it('is nothing when it has no words, when there is none, and outside of the text', () => {
    for (const from of [el.lastElementChild, el.lastChild, el, document.body, null]) {
      expect(blockOf(el, from)).toBeNull();
      expect(blockSpan(el, from)).toBeNull();
    }
  });
});

describe('the spans of all blocks', () => {
  it('are the same as those of each block alone', () => {
    const el = body('before<h2> A <i>title</i></h2> <ul><li>One <b>bold</b> word</li><li> <p>Two </p><p> </p></li></ul>between<blockquote><p>Three</p></blockquote><pre>\n4\n</pre>after');
    const blocks = blocksOf(el);
    expect(blocks.length).toBe(5);
    expect(spansOf(el, blocks)).toEqual(blocks.map((b) => blockSpan(el, b)));
    expect(spansOf(el, blocks).map((s) => el.textContent!.slice(s.start, s.end))).toEqual(['A title', 'One bold word', 'Two', 'Three', '4']);
  });
});

it('keeps the same UTF-16 bookmark across inline text, leading whitespace and repainted marks', () => {
  const el = body('<h1>Title</h1><p> <b>  </b> ⛄ <i>🚲 green</i> path </p>');
  const block = el.querySelector('p')!;
  const span = blockSpan(el, block)!;
  const word = el.textContent!.indexOf('green');
  const offset = () => {
    const node = textNodesOf(block).find((n) => n.data.includes('green'))!;
    return offsetInBlock(block, span, node, node.data.indexOf('green'));
  };
  expect(offset()).toBe(word);
  paintMarks(el, [{ id: 'a', start: word, end: word + 5, color: 'yellow' }]);
  expect(offset()).toBe(word);
  paintMarks(el, []);
  expect(offset()).toBe(word);
  const nodes = textNodesOf(block);
  expect(offsetInBlock(block, span, nodes[0]!, 0)).toBe(span.start);
  const last = nodes.at(-1)!;
  expect(offsetInBlock(block, span, last, last.length)).toBe(span.end - 1);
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
