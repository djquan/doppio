import { resolveSpan, type Span } from '../../src/reader/anchor.ts';
import type { PageHighlight } from '../messages.ts';

/** What a page shows as text. Its body, as far as Doppio's copy can have it too. */
export interface PageText {
  text: string;
  nodes: Text[];
  /** Where each node starts in `text`. */
  starts: number[];
}

const NO_TEXT = new Set('script style noscript template input textarea select button svg canvas audio video object embed iframe'.split(' '));
const hasNone = (el: Element) => NO_TEXT.has(el.localName) || (el.getAttribute('contenteditable') ?? 'false') !== 'false';

/** Chrome says that an element with `display: contents` is not visible, but what is in it can be. */
const passesOn = (el: Element) => getComputedStyle(el).display === 'contents';

/** With `hidden`, also what is not on show now, such as another tab of the page. */
export function readPage({ hidden = false } = {}): PageText {
  const nodes: Text[] = [];
  const starts: number[] = [];
  const parts: string[] = [];
  let length = 0;
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, (node) => {
    if (node instanceof Element) return hasNone(node) || !(hidden || node.checkVisibility() || passesOn(node)) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_SKIP;
    const parent = node.parentElement!;
    return hidden || parent.checkVisibility({ visibilityProperty: true }) || passesOn(parent) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
  });
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    nodes.push(node);
    starts.push(length);
    parts.push(node.data);
    length += node.data.length;
  }
  return { text: parts.join(''), nodes, starts };
}

/** The first index from 0 to `length` that passes. All after it must pass too. */
function firstWhere(length: number, passes: (i: number) => boolean): number {
  let [low, high] = [0, length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (passes(middle)) high = middle;
    else low = middle + 1;
  }
  return low;
}

/** Where a range is in the text. It can start and end in what is no text, such as a picture. */
export function spanOf({ text, nodes, starts }: PageText, range: Range): Span {
  const at = (i: number) => starts[i] ?? text.length;
  const first = firstWhere(nodes.length, (i) => range.comparePoint(nodes[i]!, nodes[i]!.length) >= 0);
  const after = firstWhere(nodes.length, (i) => range.comparePoint(nodes[i]!, 0) > 0);
  const start = nodes[first] === range.startContainer ? at(first) + range.startOffset : at(first);
  const end = nodes[after - 1] === range.endContainer ? at(after - 1) + range.endOffset : at(after);
  return { start, end: Math.max(start, end) };
}

export function rangeOf({ nodes, starts }: PageText, { start, end }: Span): Range {
  const first = firstWhere(nodes.length, (i) => starts[i]! > start) - 1;
  const last = firstWhere(nodes.length, (i) => starts[i]! >= end) - 1;
  const range = document.createRange();
  range.setStart(nodes[first]!, start - starts[first]!);
  range.setEnd(nodes[last]!, end - starts[last]!);
  return range;
}

export const collapse = (text: string) => text.replace(/\s{2,}|[^\S ]/g, ' ');

/** Finds highlights in a text, whatever the whitespace on either side. */
export function finderIn(text: string): (highlight: Pick<PageHighlight, 'quote' | 'around'>) => Span | null {
  const flat = collapse(text);
  /** Where a run of whitespace ended in `flat`, and how much shorter it had made the text by then. */
  const ends: number[] = [];
  const cuts: number[] = [];
  for (let cut = 0, runs = /\s{2,}/g, run = runs.exec(text); run; run = runs.exec(text)) {
    ends.push(run.index - cut + 1);
    cuts.push((cut += run[0].length - 1));
  }
  const back = (at: number) => at + (cuts[firstWhere(ends.length, (i) => ends[i]! > at) - 1] ?? 0);
  return ({ quote, around }) => {
    const anchor = around && { content_id: 0, start: around.start, end: 0, prefix: collapse(around.prefix), suffix: collapse(around.suffix) };
    const span = resolveSpan(flat, { quote: collapse(quote).trim(), anchor }, -1);
    return span && { start: back(span.start), end: back(span.end - 1) + 1 };
  };
}
