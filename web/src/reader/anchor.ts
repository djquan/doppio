import type { Anchor, HighlightColor } from '../api/types.ts';
import { wholeContext } from '../lib/highlight.ts';

/** The canonical text of an article body is the `textContent` of the element it was put in. */

const CONTEXT = 32;

export interface Span {
  start: number;
  end: number;
}

export function textNodesOf(container: Node): Text[] {
  const out: Text[] = [];
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) out.push(n as Text);
  return out;
}

/** UTF-16 offsets of a range into the container's text, with outer whitespace trimmed. */
export function spanOfRange(container: Element, range: Range): Span | null {
  if (!container.contains(range.startContainer) || !container.contains(range.endContainer)) return null;
  const head = document.createRange();
  head.selectNodeContents(container);
  head.setEnd(range.startContainer, range.startOffset);
  const start = head.toString().length;
  const end = start + range.toString().length;
  return trimmed(container.textContent ?? '', { start, end });
}

export function trimmed(text: string, span: Span): Span | null {
  let { start, end } = span;
  while (start < end && /\s/.test(text[start]!)) start++;
  while (end > start && /\s/.test(text[end - 1]!)) end--;
  return end > start ? { start, end } : null;
}

export function contextFor(text: string, span: Span) {
  return wholeContext({
    prefix: text.slice(Math.max(0, span.start - CONTEXT), span.start),
    suffix: text.slice(span.end, span.end + CONTEXT),
  });
}

export function anchorFor(text: string, span: Span, contentId: number): { quote: string; anchor: Anchor } {
  return {
    quote: text.slice(span.start, span.end),
    anchor: {
      content_id: contentId,
      start: span.start,
      end: span.end,
      ...contextFor(text, span),
    },
  };
}

const collapsed = (text: string) => text.trim().replace(/\s+/g, ' ');

/** Where a highlight sits in this text, or null when it cannot be placed. */
export function resolveSpan(
  text: string,
  h: { quote: string; anchor?: Anchor | null },
  contentId: number,
): Span | null {
  const { quote, anchor } = h;
  if (!quote) return null;
  // A quote that was taken from the web page itself has its whitespace collapsed.
  if (anchor && anchor.content_id === contentId && collapsed(text.slice(anchor.start, anchor.end)) === collapsed(quote)) {
    return { start: anchor.start, end: anchor.end };
  }
  const hits: number[] = [];
  for (let i = text.indexOf(quote); i !== -1; i = text.indexOf(quote, i + 1)) hits.push(i);
  if (hits.length === 0) return looseMatch(text, quote);
  if (hits.length === 1 || !anchor) return { start: hits[0]!, end: hits[0]! + quote.length };
  const score = (i: number) => {
    let s = 0;
    const before = text.slice(Math.max(0, i - anchor.prefix.length), i);
    const after = text.slice(i + quote.length, i + quote.length + anchor.suffix.length);
    for (let k = 1; k <= Math.min(before.length, anchor.prefix.length); k++) {
      if (before[before.length - k] === anchor.prefix[anchor.prefix.length - k]) s++;
      else break;
    }
    for (let k = 0; k < Math.min(after.length, anchor.suffix.length); k++) {
      if (after[k] === anchor.suffix[k]) s++;
      else break;
    }
    return s * 1e9 - Math.abs(i - anchor.start);
  };
  const best = hits.reduce((a, b) => (score(b) > score(a) ? b : a));
  return { start: best, end: best + quote.length };
}

function looseMatch(text: string, quote: string): Span | null {
  const words = quote.trim().split(/\s+/).filter(Boolean);
  if (words.length === 0) return null;
  const pattern = words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('\\s+');
  const m = new RegExp(pattern).exec(text);
  return m ? { start: m.index, end: m.index + m[0].length } : null;
}

export interface Placement extends Span {
  id: string;
  color: HighlightColor;
}

export function clearMarks(container: Element): void {
  const marks = container.querySelectorAll('mark[data-hid]');
  for (const mark of Array.from(marks).reverse()) {
    const parent = mark.parentNode;
    if (!parent) continue;
    while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
    parent.removeChild(mark);
  }
  container.normalize();
}

/** Wrap each placement in `<mark>` elements. The container's text does not change. */
export function paintMarks(container: Element, placements: Placement[]): void {
  clearMarks(container);
  const nodes = textNodesOf(container);
  const starts: number[] = [];
  let length = 0;
  for (const node of nodes) {
    starts.push(length);
    length += node.data.length;
  }
  const split = (i: number, offset: number) => {
    nodes.splice(i + 1, 0, nodes[i]!.splitText(offset - starts[i]!));
    starts.splice(i + 1, 0, offset);
  };
  // From the last highlight to the first, so a split never moves a node that is still to be found.
  let first = nodes.length - 1;
  for (const p of placements.filter((p) => p.start < Math.min(p.end, length)).sort((a, b) => b.start - a.start || a.end - b.end)) {
    while (starts[first]! > p.start) first--;
    if (starts[first]! < p.start) split(first++, p.start);
    let tabIndex = 0;
    for (let i = first; i < nodes.length && starts[i]! < p.end; i++) {
      const node = nodes[i]!;
      if (!node.data) continue;
      if (starts[i]! + node.data.length > p.end) split(i, p.end);
      const mark = document.createElement('mark');
      mark.className = 'hl';
      mark.dataset.hid = p.id;
      mark.dataset.ink = p.color;
      mark.setAttribute('role', 'button');
      mark.setAttribute('aria-describedby', 'mark-hint');
      mark.tabIndex = tabIndex;
      tabIndex = -1;
      node.before(mark);
      mark.append(node);
    }
  }
}

/** The place in the page of one position in the container's text. */
export function rangeAt(container: Element, offset: number): Range | null {
  let at = 0;
  for (const node of textNodesOf(container)) {
    if (at + node.data.length > offset) {
      const range = document.createRange();
      range.setStart(node, offset - at);
      range.setEnd(node, offset - at + 1);
      return range;
    }
    at += node.data.length;
  }
  return null;
}

const BLOCKS = 'p, li, blockquote, h1, h2, h3, h4, h5, h6, pre, figcaption';

/** The innermost readable block around a node, unless it has no words. */
export function blockOf(container: Element, from: Node | null): Element | null {
  const el = (from instanceof Element ? from : from?.parentElement)?.closest(BLOCKS);
  return el && container.contains(el) && el.textContent?.trim() ? el : null;
}

/** That block as a span of the container's text, which takes time in a long one. */
export function blockSpan(container: Element, from: Node | null): Span | null {
  const el = blockOf(container, from);
  if (!el) return null;
  const range = document.createRange();
  range.selectNodeContents(el);
  return spanOfRange(container, range);
}

export function blocksOf(container: Element): Element[] {
  return Array.from(container.querySelectorAll(BLOCKS)).filter((el) => !el.querySelector(BLOCKS) && (el.textContent ?? '').trim());
}

/** The spans of blocks from `blocksOf`, in one walk over the text. */
export function spansOf(container: Element, blocks: Element[]): Span[] {
  const spans: Span[] = [];
  let at = 0;
  for (const node of textNodesOf(container)) {
    const end = at + node.data.length;
    if (blocks[spans.length]?.contains(node)) spans.push({ start: at, end });
    else if (blocks[spans.length - 1]?.contains(node)) spans.at(-1)!.end = end;
    at = end;
  }
  const text = container.textContent ?? '';
  return spans.map((span) => trimmed(text, span)!);
}

export interface MarginItem {
  id: string;
  top: number;
  height: number;
}

/** Slide margin notes down until none overlaps the one above it. */
export function layoutMargin(items: MarginItem[], gap: number): Map<string, number> {
  const out = new Map<string, number>();
  let floor = -Infinity;
  for (const it of [...items].sort((a, b) => a.top - b.top)) {
    const y = Math.max(it.top, floor);
    out.set(it.id, y);
    floor = y + it.height + gap;
  }
  return out;
}
