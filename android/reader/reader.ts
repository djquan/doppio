import type { Anchor, HighlightColor, ReadingPosition } from '../../web/src/api/types.ts';
import { anchorFor, blocksOf, blockSpan, paintMarks, rangeAt, spanOfRange, textNodesOf, type Placement, type Span } from '../../web/src/reader/anchor.ts';
import { resolveIn } from '../../web/src/reader/quotes.ts';
import { indexArticle } from '../../web/src/reader/find.ts';
import './reader.css';

/** What the app shows here. The names are those of `PageState` in Page.kt. */
interface State {
  title: string;
  byline: string[];
  /** The feed the article is from, which can be opened. */
  feed: string | null;
  tags: string[];
  notice: { text: string; hint: string | null; failed: boolean; original: boolean } | null;
  body: { document: string; content_id: number } | null;
  /** A book or a PDF, where progress is a place in the text. In an article it is how far the page was scrolled. */
  book: boolean;
  highlights: { id: string; quote: string; anchor: Anchor | null; color: HighlightColor }[];
  next: string | null;
  archivable: boolean;
  look: { theme: string; size: string; width: string; font_scale: number; top: number; bottom: number };
  /** Where to start: at a highlight, at the line that was read last, or as far down as the person got. */
  start: { highlight: string | null; line: Line | null; progress: number; position: ReadingPosition | null };
}

/** A place in the text, and how far below the reading line it was drawn, in CSS pixels. */
interface Line {
  offset: number;
  below: number;
}

declare const native: { postMessage(message: string): void };
const tell = (type: string, rest: object = {}) => native.postMessage(JSON.stringify({ type, ...rest }));

const el = (id: string) => document.getElementById(id)!;
const [title, byline, tags, notice, body, end, back] = ['title', 'byline', 'tags', 'notice', 'body', 'end', 'back'].map(el) as [HTMLElement, HTMLElement, HTMLElement, HTMLElement, HTMLElement, HTMLElement, HTMLElement];
const page = document.documentElement;
const missing = new Set<HTMLImageElement>();
const pictures = el('images');

body.addEventListener('error', ({ target }) => {
  if (!(target instanceof HTMLImageElement)) return;
  const path = target.getAttribute('src');
  if (!path?.startsWith('/api/v1/images/')) return;
  missing.add(target);
  pictures.hidden = false;
  tell('imageFailed', { path });
}, true);

function retryImages() {
  for (const image of missing) image.src = image.src;
  missing.clear();
  pictures.hidden = true;
}

el('retry-images').onclick = retryImages;
window.addEventListener('online', retryImages);

let state: State | null = null;
let drawn = '';
let drawnContentId: number | null = null;
let started = false;
let blocks: Element[] = [];
let line: Line | null = null;
/** How long the text is. */
let length = 0;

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
    const { text, hint, failed, original } = next.notice;
    const said = [make('p', text)];
    if (hint) said.push(Object.assign(make('p', hint), { className: 'hint' }));
    if (failed) said.push(make('button', 'Try again', () => tell('refetch')));
    if (failed && original) said.push(make('button', 'Open original', () => tell('original')));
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
    missing.clear();
    pictures.hidden = true;
    body.innerHTML = html;
    drawn = key;
    drawnContentId = next.body!.content_id;
    block = null;
    blocks = blocksOf(body);
    length = body.textContent!.length;
    endDetour();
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
  if (!from) return;
  const resolve = resolveIn(text, from.content_id);
  const placed: Placement[] = [];
  const lost: string[] = [];
  for (const h of highlights) {
    const span = resolve(h);
    if (span) placed.push({ id: h.id, ...span, color: h.color });
    else lost.push(h.id);
  }
  // Painting takes a selection apart, so it only happens when a highlight changed.
  const now = JSON.stringify([drawn, placed]);
  if (now !== painted) {
    paintMarks(body, placed);
    // Marking a passage splits text nodes the active search may still point to.
    if (search) find(search.query, 0, search.at);
  }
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
  const led = lead(at);
  noteLine();
  if (led) put = scrollY;
  const here = placeInBook();
  // The person may have scrolled before the fonts were here. That is a move, and not where the book opened.
  tell('started', { progress: here === null || led ? here : 0, searchable: !!(length && CSS.highlights) });
  tell('line', { line, progress: here });
}

function resume(position: ReadingPosition): void {
  if (!started || state?.book || position.content_id !== drawnContentId || position.offset < 0 || position.offset >= length) return;
  endDetour();
  preview = null;
  line = { offset: position.offset, below: 0 };
  goToLine();
  tell('line', { line, progress: null });
}

/** Go to where the person wants to start. False if that is the top, where the page is anyway. */
function lead(at: State['start']): boolean {
  if (at.highlight && jump(at.highlight)) return true;
  const inBook = state!.book && at.progress > 0 && at.progress < 1;
  if (at.line || inBook) {
    line = at.line ?? { offset: Math.floor(at.progress * length), below: 0 };
    goToLine();
    return true;
  }
  if (state!.book || at.progress <= 0 || at.progress >= 0.97) return false;
  if (at.position && at.position.content_id === drawnContentId && at.position.offset >= 0 && at.position.offset < length) {
    line = { offset: at.position.offset, below: 0 };
    goToLine();
  } else if (at.progress > 0.02) scrollTo(0, at.progress * lowest());
  else return false;
  return true;
}

const lowest = () => page.scrollHeight - innerHeight;

/** How far into a book the person is, as in web/src/reader/place.svelte.ts. */
function placeInBook(): number | null {
  if (!state!.book || !length || detour) return null;
  return lowest() > 0 && scrollY >= lowest() - 2 ? 1 : (line?.offset ?? 0) / length;
}

/** The words a person is about at, a third down the screen. */
const eye = () => innerHeight / 3;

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
  const at = rangeAt(body, line.offset)?.getBoundingClientRect();
  if (at) scrollBy(0, at.top - eye() - line.below);
  put = scrollY;
}

let width = 0;
let height = 0;
let size = '';
const isResized = () => width > 0 && (width !== body.clientWidth || height !== innerHeight || size !== getComputedStyle(body).fontSize);
function resized(): void {
  // Folding goes through many sizes, and one of them is none.
  if (!body.clientWidth || !innerHeight) return;
  const changed = isResized();
  [width, height, size] = [body.clientWidth, innerHeight, getComputedStyle(body).fontSize];
  if (changed && started) {
    if (preview) {
      preview.top = scrollY;
      if (search) reveal(search.matches.range(search.at));
    } else goToLine();
  }
}
new ResizeObserver(resized).observe(body);
// Eye level also moves when the viewport changes height without reflowing the text.
addEventListener('resize', resized);

/** The person followed a link to a note, and may want to go back. Until then they are still where the link is. */
let detour: { link: Element; top: number; note: Element; progress: number; line: Line | null } | null = null;

function endDetour(): void {
  detour = null;
  back.hidden = true;
}

/** Follow a link inside the article. A link back to where the detour began ends it. */
function follow(link: Element, target: Element): void {
  if (detour && target.contains(detour.link)) return comeBack();
  noteLine();
  const from = detour ?? { link, top: link.getBoundingClientRect().top, progress: scrolledTo(), line };
  scrollBy(0, target.getBoundingClientRect().top - state!.look.top - 16);
  detour = { ...from, note: target };
  back.hidden = false;
}

function comeBack(): void {
  if (!detour) return;
  scrollBy(0, detour.link.getBoundingClientRect().top - detour.top);
  endDetour();
}
back.addEventListener('click', comeBack);

const scrolledTo = () => (lowest() > 0 ? Math.min(1, Math.max(0, scrollY / lowest())) : 1);

type Index = ReturnType<typeof indexArticle>;
let search: { query: string; index: Index; matches: ReturnType<Index>; at: number } | null = null;
/** A jump to a match is not reading progress, even when dismissing the keyboard moves the page. */
let preview: { top: number; progress: number } | null = null;

function find(query: string | null, by: number, repaintAt?: number): void {
  if (!started || !CSS.highlights) return;
  CSS.highlights.delete('doppio-find');
  if (!query?.trim()) {
    search = null;
    return tell('matches', { position: 0, total: 0 });
  }
  if (repaintAt !== undefined || search?.query !== query) {
    const index = repaintAt === undefined && search ? search.index : indexArticle(body);
    search = { query, index, matches: index(query), at: repaintAt ?? 0 };
  }
  const total = search.matches.count;
  search.at = total ? (search.at + by + total) % total : 0;
  const range = search.matches.range(search.at);
  if (range) {
    CSS.highlights.set('doppio-find', new Highlight(range));
    reveal(range);
  }
  tell('matches', { position: total ? search.at + 1 : 0, total });
}

function reveal(range: Range | null): void {
  const box = range?.getClientRects()[0];
  if (!range || !box) return;
  const pane = range.startContainer.parentElement?.closest('pre, table');
  if (pane) {
    const rect = pane.getBoundingClientRect();
    if (box.left < rect.left || box.right > rect.right) pane.scrollLeft += box.left - rect.left - 12;
  }
  const { top, bottom } = state!.look;
  if (box.top >= top && box.bottom <= innerHeight - bottom) return;
  const progress = preview?.progress ?? detour?.progress ?? scrolledTo();
  endDetour();
  scrollBy(0, box.top - Math.max(top, eye()));
  preview = { top: scrollY, progress };
}

let turn = 0;
let last = 0;
let tucked = false;
let due = false;
const readingArticle = () => !state!.book && !preview && !detour && !isResized() && isMoved() ? drawnContentId : null;
function report(): void {
  due = false;
  if ((scrollY - last) * (last - turn) < 0) turn = last;
  last = scrollY;
  if (scrollY < 80 || scrollY > lowest() - 80 || turn - scrollY > 24) tucked = false;
  else if (scrollY - turn > 40) tucked = true;
  // While every line moves, the note is elsewhere until the page went back to it.
  if (detour && !isResized() && Math.abs(detour.note.getBoundingClientRect().top) > 2 * innerHeight) endDetour();
  if (preview && !isResized() && Math.abs(scrollY - preview.top) > 2) preview = null;
  tell('scroll', {
    progress: preview?.progress ?? detour?.progress ?? scrolledTo(), tucked,
    past: title.getBoundingClientRect().bottom < state!.look.top, reading_content_id: readingArticle(),
  });
}
let still: ReturnType<typeof setTimeout> | undefined;
addEventListener('scroll', () => {
  if (!started) return;
  if (!due) requestAnimationFrame(report);
  due = true;
  clearTimeout(still);
  still = setTimeout(() => {
    if (preview) return;
    const content_id = readingArticle();
    noteLine();
    const position = line && content_id ? { content_id, offset: line.offset } : null;
    tell('line', { line: detour ? detour.line : line, progress: placeInBook(), position, length });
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
    const target = body.querySelector(`[id="${CSS.escape(decodeURIComponent(href.slice(1)))}"]`);
    if (target) follow(link!, target);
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
  const span = chosen ?? (block && blockSpan(body, block));
  const made = chosen ? undefined : marks.find((m) => m.start === span?.start && m.end === span.end)?.id;
  tell('take', { picked: pick(span), note, made: made ?? null });
}

Object.assign(window, { doppio: { show, jump, resume, turnPage, stepBlock, take, find, deselect: () => getSelection()?.removeAllRanges() } });
tell('ready');
