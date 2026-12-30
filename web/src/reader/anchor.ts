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
  const span = offsetsOf(container, range);
  return span && trimmed(container.textContent ?? '', span);
}

function offsetsOf(container: Element, range: Range): Span | null {
  if (!container.contains(range.startContainer) || !container.contains(range.endContainer)) return null;
  const head = document.createRange();
  head.selectNodeContents(container);
  head.setEnd(range.startContainer, range.startOffset);
  const start = head.toString().length;
  const end = start + range.toString().length;
  return { start, end };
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

export interface Placement extends Span {
  id: string;
  color: HighlightColor;
}

export function clearMarks(container: Element): void {
  const marks = container.querySelectorAll('mark[data-hid]');
  if (!marks.length) return;
  for (const mark of Array.from(marks).reverse()) {
    const parent = mark.parentNode;
    if (!parent) continue;
    while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
    parent.removeChild(mark);
  }
  container.normalize();
}

/** Wrap each placement in `<mark>` elements. The container's text does not change. */
export function paintMarks(container: Element, placements: Placement[], previous?: Placement[]): void {
  // Replacing a focused mark or a text node in a selection makes the browser drop it.
  if (previous?.length === placements.length && placements.every(({ id, start, end }, i) => {
    const was = previous[i]!;
    return id === was.id && start === was.start && end === was.end;
  })) {
    if (placements.every((p, i) => p.color === previous[i]!.color)) return;
    const colors = new Map(placements.map((p) => [p.id, p.color]));
    for (const mark of container.querySelectorAll<HTMLElement>('mark[data-hid]')) {
      const color = colors.get(mark.dataset.hid!);
      if (color && color !== mark.dataset.ink) mark.dataset.ink = color;
    }
    return;
  }
  const active = container.ownerDocument.activeElement;
  const focused = active instanceof HTMLElement && container.contains(active) ? active.dataset.hid : undefined;
  const selection = container.ownerDocument.getSelection();
  const range = selection?.rangeCount === 1 && !selection.isCollapsed ? selection.getRangeAt(0) : null;
  const span = range && offsetsOf(container, range);
  const backwards = range && range.endContainer === selection?.anchorNode && range.endOffset === selection.anchorOffset;

  clearMarks(container);
  wrapMarks(container, placements);

  if (focused) {
    const marks = container.querySelectorAll<HTMLElement>('mark[data-hid][tabindex="0"]');
    Array.from(marks).find((m) => m.dataset.hid === focused)?.focus({ preventScroll: true });
  }
  // Keep the original whitespace and direction while the reader is still extending a selection.
  if (selection && span && span.start < span.end) {
    const from = rangeAt(container, span.start);
    const to = rangeAt(container, span.end - 1);
    if (!from || !to) return;
    if (backwards) selection.setBaseAndExtent(to.endContainer, to.endOffset, from.startContainer, from.startOffset);
    else selection.setBaseAndExtent(from.startContainer, from.startOffset, to.endContainer, to.endOffset);
  }
}

/** For freshly inserted text, before it can hold a selection or a focused mark. */
export function wrapMarks(container: Element, placements: Placement[]): void {
  if (!placements.length) return;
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

/** Count UTF-16 units up to the caret without serializing the paragraph on every scroll. */
export function offsetInBlock(block: Element, span: Span, target: Text, offset: number): number {
  const walker = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
  let chars = 0;
  for (let node = walker.nextNode(); node instanceof Text; node = walker.nextNode()) {
    const leading = chars === 0 ? node.length - node.data.trimStart().length : 0;
    const end = node === target ? offset : node.length;
    chars += Math.max(0, end - leading);
    if (node === target) break;
  }
  return Math.min(span.end - 1, span.start + chars);
}

/** A word on the visible line. */
export function offsetOnLine(block: Element, span: Span, y: number): number {
  const box = block.getBoundingClientRect();
  const caret = document.caretPositionFromPoint?.(box.left + box.width / 2, y);
  if (caret?.offsetNode instanceof Text && block.contains(caret.offsetNode)) {
    return offsetInBlock(block, span, caret.offsetNode, caret.offset);
  }
  const part = box.height ? Math.max(0, Math.min(1, (y - box.top) / box.height)) : 0;
  return Math.min(span.end - 1, Math.round(span.start + (span.end - span.start) * part));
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
