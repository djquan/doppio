import type { Anchor, HighlightColor } from '../../web/src/api/types.ts';
import { anchorFor, blockAt, blocksOf, paintMarks, resolveSpan, spanOfRange, textNodesOf, type Placement, type Span } from '../../web/src/reader/anchor.ts';
import './reader.css';

/** What the app shows here. The names are those of `PageState` in Page.kt. */
interface State {
  title: string;
  byline: string[];
  /** The feed the article is from, which can be opened. */
  feed: string | null;
  tags: string[];
  notice: { text: string; hint: string | null; failed: boolean } | null;
  body: { document: string; content_id: number } | null;
  highlights: { id: string; quote: string; anchor: Anchor | null; color: HighlightColor }[];
  next: string | null;
  archivable: boolean;
  look: { theme: string; size: string; width: string; font_scale: number; top: number; bottom: number };
  /** Where to start: at a highlight, at the line that was read last, or as far down as the person got. */
  start: { highlight: string | null; line: Line | null; progress: number };
}

/** A place in the text, and how far below the reading line it was drawn, in CSS pixels. */
interface Line {
  offset: number;
  below: number;
}

declare const native: { postMessage(message: string): void };
const tell = (type: string, rest: object = {}) => native.postMessage(JSON.stringify({ type, ...rest }));

const el = (id: string) => document.getElementById(id)!;
const [title, byline, tags, notice, body, end] = ['title', 'byline', 'tags', 'notice', 'body', 'end'].map(el) as [HTMLElement, HTMLElement, HTMLElement, HTMLElement, HTMLElement, HTMLElement];
const page = document.documentElement;

let state: State | null = null;
let drawn = '';
let started = false;
let blocks: Element[] = [];
let line: Line | null = null;

const make = (tag: string, text: string, onclick?: () => void) => Object.assign(document.createElement(tag), { textContent: text, onclick: onclick ?? null });

async function show(next: State): Promise<void> {
  state = next;
  const { look } = next;
  page.dataset.theme = look.theme;
  page.dataset.size = look.size;
  page.dataset.width = look.width;
  page.style.setProperty('--font-scale', String(look.font_scale));
  page.style.setProperty('--top', `${look.top}px`);
  page.style.setProperty('--bottom', `${look.bottom}px`);

  title.textContent = next.title;
  byline.replaceChildren(
    ...next.byline.map((part) => make('span', part)),
    ...(next.feed ? [make('button', next.feed, () => tell('feed'))] : []),
  );
  tags.replaceChildren(make('button', next.tags.length ? next.tags.join(', ') : 'Add a tag', () => tell('tags')));
  if (next.tags.length) tags.firstElementChild!.ariaLabel = `Tags: ${next.tags.join(', ')}. Edit`;
  notice.hidden = !next.notice;
  if (next.notice) {
    const { text, hint, failed } = next.notice;
    const said = [make('p', text)];
    if (hint) said.push(Object.assign(make('p', hint), { className: 'hint' }));
    if (failed) said.push(make('button', 'Try again', () => tell('refetch')), make('button', 'Open original', () => tell('original')));
    if (notice.textContent !== said.map((p) => p.textContent).join('')) notice.replaceChildren(...said);
  }
  end.replaceChildren(...(next.archivable ? [make('button', 'Archive', () => tell('archive'))] : []));
  if (next.next) {
    const on = make('button', '', () => tell('next'));
    on.append(make('small', 'Next'), next.next);
    end.append(on);
  }

  const key = next.body ? `${next.body.document}/${next.body.content_id}` : '';
  if (key && key !== drawn) {
    const html = await (await fetch(`/article/${key}`)).text();
    if (state !== next) return;
    body.innerHTML = html;
    drawn = key;
    block = null;
    blocks = blocksOf(body);
  }
  if (!drawn) return;
  mark();
  if (!started) {
    started = true;
    // The height of the text is not final before its fonts are here.
    await document.fonts.ready;
    begin(next.start);
  }
}

function mark(): void {
  const { highlights, body: from } = state!;
  const text = body.textContent ?? '';
  const placed: Placement[] = [];
  const lost: string[] = [];
  for (const h of highlights) {
    const span = resolveSpan(text, h, from!.content_id);
    if (span) placed.push({ id: h.id, ...span, color: h.color });
    else lost.push(h.id);
  }
  // Painting takes a selection apart, so it only happens when a highlight changed.
  const now = JSON.stringify([drawn, placed]);
  if (now !== painted) paintMarks(body, placed);
  painted = now;
  marks = placed;
  tell('unplaced', { ids: lost });
}
let painted = '';
let marks: Placement[] = [];

const marksOf = (id: string) => [...body.querySelectorAll<HTMLElement>(`mark[data-hid="${CSS.escape(id)}"]`)];

function jump(id: string): boolean {
  const marks = marksOf(id);
  marks[0]?.scrollIntoView({ block: 'center' });
  for (const m of marks) {
    m.dataset.flash = '';
    setTimeout(() => delete m.dataset.flash, 1300);
  }
  return marks.length > 0;
}

function begin(at: State['start']): void {
  if (at.highlight && jump(at.highlight)) {
    // The highlight is where the person wants to be.
  } else if (at.line) {
    line = at.line;
    goToLine();
  } else if (at.progress > 0.02 && at.progress < 0.97) {
    scrollTo(0, at.progress * (page.scrollHeight - innerHeight));
  }
  noteLine();
  tell('started');
}

/** The words a person is about at, a third down the screen. */
const eye = () => innerHeight / 3;

function rectAt(offset: number): DOMRect | null {
  let left = offset;
  for (const node of textNodesOf(body)) {
    if (left < node.data.length) return rectOf(node, left);
    left -= node.data.length;
  }
  return null;
}

function rectOf(node: Text, offset: number): DOMRect {
  const range = document.createRange();
  range.setStart(node, offset);
  range.setEnd(node, offset + 1);
  return range.getBoundingClientRect();
}

/** The first position in `0 until size` where `after` holds, or `size`. */
function firstAfter(size: number, after: (at: number) => boolean): number {
  let [from, to] = [0, size];
  while (from < to) {
    const mid = (from + to) >> 1;
    if (after(mid)) to = mid;
    else from = mid + 1;
  }
  return from;
}

function noteLine(): void {
  // The text was laid out anew and has yet to go back to the line that is known.
  if (started && (isResized() || !isMoved())) return;
  put = -Infinity;
  if (!started || !blocks.length || scrollY <= 0) return void (line = null);
  const y = eye();
  const block = blocks[firstAfter(blocks.length, (i) => blocks[i]!.getBoundingClientRect().top > y) - 1];
  if (!block) return void (line = null);
  const nodes = textNodesOf(block).filter((n) => n.data.trim());
  const at = Math.max(0, firstAfter(nodes.length, (i) => rectOf(nodes[i]!, 0).top > y) - 1);
  const node = nodes[at]!;
  const char = Math.max(0, firstAfter(node.data.length, (i) => rectOf(node, i).top > y) - 1);
  const range = document.createRange();
  range.selectNodeContents(body);
  range.setEnd(node, char);
  line = { offset: range.toString().length, below: rectOf(node, char).top - y };
}

/** Where the last resize put the page. Until the person scrolls on from there, the line stays the one they chose. */
let put = -Infinity;
const isMoved = () => Math.abs(scrollY - put) > 24;

/** Unfolding a phone, turning it or changing the size of the text moves every line. This one stays. */
function goToLine(): void {
  if (!line) return;
  const at = rectAt(line.offset);
  if (at) scrollBy(0, at.top - eye() - line.below);
  put = scrollY;
}

let width = 0;
let size = '';
const isResized = () => width > 0 && (width !== body.clientWidth || size !== getComputedStyle(body).fontSize);
new ResizeObserver(() => {
  // Folding goes through many sizes, and one of them is none.
  if (!body.clientWidth) return;
  const resized = isResized();
  [width, size] = [body.clientWidth, getComputedStyle(body).fontSize];
  if (resized && started) goToLine();
}).observe(body);

let turn = 0;
let last = 0;
let tucked = false;
let due = false;
function report(): void {
  due = false;
  const max = page.scrollHeight - innerHeight;
  if ((scrollY - last) * (last - turn) < 0) turn = last;
  last = scrollY;
  if (scrollY < 80 || scrollY > max - 80 || turn - scrollY > 24) tucked = false;
  else if (scrollY - turn > 40) tucked = true;
  tell('scroll', { progress: max > 0 ? Math.min(1, Math.max(0, scrollY / max)) : 1, tucked, past: title.getBoundingClientRect().bottom < state!.look.top });
}
let still: ReturnType<typeof setTimeout> | undefined;
addEventListener('scroll', () => {
  if (!started) return;
  if (!due) requestAnimationFrame(report);
  due = true;
  clearTimeout(still);
  still = setTimeout(() => {
    noteLine();
    tell('line', { line });
  }, 120);
}, { passive: true });

function selected(): Span | null {
  const selection = getSelection();
  const range = selection?.rangeCount && !selection.isCollapsed ? selection.getRangeAt(0) : null;
  return range && drawn ? spanOfRange(body, range) : null;
}

const pick = (span: Span | null) => span && anchorFor(body.textContent ?? '', span, state!.body!.content_id);

let settle: ReturnType<typeof setTimeout> | undefined;
document.addEventListener('selectionchange', () => {
  clearTimeout(settle);
  settle = setTimeout(() => {
    tell('selection', { picked: pick(selected()) });
  }, 140);
});

body.addEventListener('keydown', (e) => {
  const mark = (e.target as Element).closest<HTMLElement>('mark[data-hid]');
  if (e.key !== 'Enter' || !mark) return;
  e.preventDefault();
  tell('mark', { id: mark.dataset.hid });
});

body.addEventListener('click', (e) => {
  const at = e.target as Element;
  const link = at.closest('a[href]');
  const href = link?.getAttribute('href');
  if (href?.startsWith('#')) {
    e.preventDefault();
    body.querySelector(`[id="${CSS.escape(decodeURIComponent(href.slice(1)))}"]`)?.scrollIntoView();
  } else if (!link && getSelection()?.isCollapsed !== false) {
    const mark = at.closest<HTMLElement>('mark[data-hid]');
    if (mark) tell('mark', { id: mark.dataset.hid });
  }
});

/** Two lines stay on screen, to go on from. */
function turnPage(by: 1 | -1): void {
  const { top, bottom } = state!.look;
  if (by > 0 && scrollY + innerHeight >= page.scrollHeight - 2) return tell('end');
  scrollBy({ top: by * (innerHeight - top - bottom - 60), behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
}

/** The paragraph the keyboard is at. */
let block: Element | null = null;

/** To the paragraph below or above. One that is higher than the screen is read to its end first. */
function stepBlock(by: 1 | -1): void {
  const box = block?.getBoundingClientRect();
  const view = innerHeight * 0.6;
  if (box && box.height > view && (by > 0 ? box.bottom > innerHeight : box.top < 0)) return scrollBy(0, by * view);
  const at = block ? blocks.indexOf(block) + by : blocks.findIndex((b) => b.getBoundingClientRect().bottom > state!.look.top);
  const next = blocks[at];
  if (!next) return scrollBy(0, by * view);
  delete (block as HTMLElement | null)?.dataset.focusedBlock;
  block = next;
  (next as HTMLElement).dataset.focusedBlock = 'key';
  next.scrollIntoView({ block: next.getBoundingClientRect().height > view ? 'start' : 'center' });
}

function take(note: boolean): void {
  const chosen = selected();
  const span = chosen ?? (block && blockAt(body, block)?.span) ?? null;
  const made = chosen ? undefined : marks.find((m) => m.start === span?.start && m.end === span.end)?.id;
  tell('take', { picked: pick(span), note, made: made ?? null });
}

Object.assign(window, { doppio: { show, jump, turnPage, stepBlock, take, deselect: () => getSelection()?.removeAllRanges() } });
tell('ready');
