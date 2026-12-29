import { COLORS, type HighlightColor } from '../../src/api/types.ts';
import { contextFor, trimmed, type Span } from '../../src/reader/anchor.ts';
import { collapse, findCollapsedIn } from '../../src/reader/quotes.ts';
import { tooLong } from '../../src/lib/limits.ts';
import { pageKey } from '../../src/lib/page-key.ts';
import type { Order } from '../messages.ts';
import { follow, gone, isStored, markOf, newMark, recolor, request, store, wordsFor, type Mark } from './marks.ts';
import { rangeOf, readPage, spanOf } from './text.ts';
import { createUi, LATE, MERGED, UNPLACED } from './ui.ts';

const SETTLED = 150;
/** After this long, a highlight that is on its way looks like one that is not saved. */
const PATIENCE = 2000;
const MOVED = 'This is another page now. Press the Doppio button in the toolbar to highlight it.';
const UPDATED = 'The extension was updated. Press the Doppio button in the toolbar to highlight this page again.';
/** A finger that stays this long selects a word. */
const RESTS = 400;
const REPLACED = 'doppio-replaced';
const STOPPED = 'Highlighting is off on this page. Press the Doppio button in the toolbar to start it again.';

/** Lets a person highlight what they read on this page. It changes nothing in the page but one element. */
function createHighlighter() {
  /** Those of this page, and what is not stored yet from an address that the page had before. Oldest first, as their ids are. */
  let marks: Mark[] = [];
  let ink: HighlightColor = 'yellow';
  /** The address that is being highlighted, and what ends that. */
  let on: { address: string; ends: AbortController } | null = null;
  /** The extension was updated, and its new script has this page now. */
  let replaced = false;
  /** What the person looked at since then, to copy it. */
  let shown: Mark | null = null;

  const isHere = (mark: Mark) => !!on && pageKey(mark.address) === pageKey(on.address);
  const isShown = (mark: Mark) => isHere(mark) && mark.fate === 'keep';
  const unsaved = () => marks.filter((mark) => mark.problem || !isStored(mark));

  const ui = createUi({
    ink: (color) => void highlight(color),
    note() {
      const mark = here() ?? highlight(ink);
      if (mark) edit(mark, 'note');
    },
    stop() {
      stop();
      if (!complain()) ui.say({ text: STOPPED, words: null });
    },
    color(mark, color) {
      ink = color;
      recolor(mark, color);
      paint();
      void save(mark);
    },
    type(mark, note) {
      mark.note = note;
      if (mark.problem?.queued) {
        mark.problem.queued = false;
        complain();
      }
      warn();
    },
    leave: (mark) => void save(mark),
    closed(mark) {
      if (place) getSelection()?.collapse(place.startContainer, place.startOffset);
      if (replaced) return void (mark === shown && letGo(mark));
      if (complaining) complain();
      if (mark.fate === 'keep') void save(mark);
    },
    delete(mark) {
      mark.fate = 'delete';
      ui.closeEditor();
      paint();
      void save(mark);
    },
    open: (mark) => void request({ kind: 'open', address: mark.address, id: mark.id }).then((done) => done.ok || ui.say({ text: `Doppio could not be opened. ${wordsFor(done)}`, words: mark.range })),
  });

  // Painting

  /** Chrome paints ranges and the page's own elements stay as they are. The latest mark is on top. */
  function paint() {
    if (replaced) return;
    const ranges = new Map<string, Range[]>();
    for (const mark of marks) {
      if (!mark.range || !isShown(mark)) continue;
      const same = ranges.get(mark.color) ?? [];
      same.push(mark.range);
      // Move this ink to the top without copying its earlier ranges.
      ranges.delete(mark.color);
      ranges.set(mark.color, same);
    }
    for (const color of COLORS) CSS.highlights.delete(`doppio-${color}`);
    for (const [color, of] of ranges) CSS.highlights.set(`doppio-${color}`, new Highlight(...of));
    CSS.highlights.set('doppio-unsaved', new Highlight(...marks.flatMap((mark) => ((mark.problem || mark.late) && isHere(mark) && mark.range) || [])));
  }

  /** The page may have taken the words away, or put new ones in their place. */
  const isIn = ({ range, words }: Mark) => !!range && range.startContainer.isConnected && range.toString() === words;
  const settle = (mark: Mark, range: Range | null) => Object.assign(mark, { range, words: range?.toString() ?? '' });

  function find() {
    let lost = marks.filter((mark) => isHere(mark) && !isIn(mark));
    // What is hidden now can come on show, but words that can be seen go first.
    for (const hidden of [false, true]) {
      if (!lost.length) break;
      const page = readPage({ hidden });
      const where = findCollapsedIn(page.text);
      for (const mark of lost) {
        const span = where(mark);
        settle(mark, span && rangeOf(page, span));
      }
      lost = lost.filter((mark) => !mark.range);
    }
    paint();
  }

  /** Look for lost words once the page is quiet, and spend little of the time on that. */
  let looking: ReturnType<typeof setTimeout> | undefined;
  let took = 0;
  function look() {
    if (looking) return;
    looking = setTimeout(() => {
      looking = undefined;
      if (!on || marks.every((mark) => !isHere(mark) || isIn(mark))) return;
      const began = performance.now();
      find();
      took = performance.now() - began;
    }, Math.max(300, took * 20));
  }

  // What the person selected

  function selected(): Range | null {
    const selection = getSelection();
    const range = selection?.rangeCount ? selection.getRangeAt(0) : null;
    return range && document.body.contains(range.commonAncestorContainer) ? range : null;
  }

  /** The highlight that the selection or the caret is in. */
  function here(): Mark | undefined {
    const range = selected();
    return range ? marks.findLast((mark) => isShown(mark) && isIn(mark) && mark.range!.comparePoint(range.startContainer, range.startOffset) === 0 && mark.range!.comparePoint(range.endContainer, range.endOffset) === 0) : undefined;
  }

  function highlight(color: HighlightColor): Mark | undefined {
    if (!on || isOver()) return;
    const range = selected();
    if (!range) return;
    const page = readPage();
    const span: Span | null = trimmed(page.text, spanOf(page, range));
    if (!span) return void ui.say({ text: 'There are no words in this that can be highlighted.', words: range });
    const quote = collapse(page.text.slice(span.start, span.end));
    const long = tooLong('quote', quote);
    if (long) return void ui.say({ text: long, words: range });

    const around = { start: span.start, ...contextFor(page.text, span) };
    const words = rangeOf(page, span);
    let mark = marks.find((other) => isShown(other) && isIn(other) && other.words === words.toString() && !other.range!.compareBoundaryPoints(Range.START_TO_START, words));
    if (mark) recolor(mark, color);
    else {
      mark = newMark({ address: on.address, quote, around, color });
      settle(mark, words);
      marks.push(mark);
    }
    ink = color;
    ui.hideBar();
    // The caret stays in the highlight, so the shortcut now opens it.
    getSelection()?.collapseToEnd();
    paint();
    ui.tell('Highlighted.');
    void save(mark, true);
    return mark;
  }

  /** Where the person was in the page before the editor opened. */
  let place: Range | null = null;
  function edit(mark: Mark, start: 'note' | 'color') {
    place = selected();
    ui.edit(mark, start);
  }

  function offer() {
    if (ui.editing || isOver()) return;
    const range = selected();
    const editable = range?.startContainer.parentElement?.isContentEditable;
    if (range && !range.collapsed && !editable && /\S/.test(range.toString())) ui.showBar(range);
    else ui.hideBar();
  }

  // Saving

  async function save(mark: Mark, isNew = false) {
    if (!marks.includes(mark) || (isStored(mark) && !mark.problem && !mark.merged) || replaced) return;
    if (mark.problem?.queued) {
      mark.problem.queued = false;
      complain();
    }
    // Before the wait: the person may leave during it.
    warn();
    const late = setTimeout(() => {
      mark.late = true;
      paint();
      ui.refresh(mark);
      ui.tell(LATE);
    }, PATIENCE);
    const saved = await store(mark);
    clearTimeout(late);
    if (saved === null) return;
    mark.late = false;
    if (!marks.includes(mark) || replaced) return;
    if (!saved && mark.problem?.why === 'gone') {
      forget(mark);
      ui.say({ text: 'This highlight was deleted in Doppio.', words: mark.range });
    } else if (mark.fate === 'deleted') {
      forget(mark);
      ui.tell('Highlight deleted.');
      if (complaining) complain();
    } else if (saved && isNew && mark.kept && !mark.kept.around) ui.say({ text: UNPLACED, words: mark.range });
    else if (saved && mark.merged && ui.editing !== mark) {
      mark.merged = false;
      ui.say({ text: MERGED, words: mark.range });
    } else if (!saved || complaining) complain();
    paint();
    ui.refresh(mark);
    warn();
  }

  let complaining = false;
  /** Say what is not saved. False when all is. */
  function complain(): boolean {
    const failed = marks.filter((mark) => mark.problem);
    const last = failed.at(-1);
    if (complaining && !last) ui.say(null);
    complaining = !!last;
    if (!last) return false;
    const one = last.fate === 'delete' ? 'The highlight is not deleted.' : last.kept ? 'The change is not saved.' : 'The highlight is not saved.';
    const many = `${failed.length} ${failed.some((mark) => mark.kept || mark.fate === 'delete') ? 'changes' : 'highlights'} are not saved.`;
    const queued = failed.every((mark) => mark.problem?.queued);
    const text = `${failed.length > 1 ? many : one} ${wordsFor(last.problem!)}${queued ? ' Kept in this browser for retry.' : ''}`;
    const words = isHere(last) ? last.range : null;
    const again = () => {
      ui.say(null);
      for (const mark of failed) void save(mark, !mark.kept);
    };
    // This script cannot save anything any more, but it still has what was typed.
    const show = () => {
      shown = last;
      edit(last, 'note');
    };
    if (last.problem!.why !== 'cut-off') ui.say({ text, words, press: ['Try again', again] });
    else if (last.fate === 'delete') ui.say({ text, words });
    else ui.say({ text: `${text} Copy what you want to keep, and highlight it again.`, words, press: ['Show it', show] });
    return true;
  }

  const ask = (e: BeforeUnloadEvent) => e.preventDefault();
  /** The browser asks before the page goes away with something that is not in Doppio. */
  function warn() {
    if (unsaved().length) addEventListener('beforeunload', ask);
    else removeEventListener('beforeunload', ask);
  }

  function forget(mark: Mark) {
    gone.add(mark.id);
    marks = marks.filter((other) => other !== mark);
    if (ui.editing === mark) ui.closeEditor();
    paint();
    warn();
  }

  // The page

  /** Highlighting ends when this is another page by now, or when the extension was replaced. */
  function isOver(): boolean {
    if (!on) return true;
    const moved = pageKey(location.href) !== pageKey(on.address);
    if (!moved && chrome.runtime?.id) return false;
    stop();
    if (!complain()) ui.say({ text: moved ? MOVED : UPDATED, words: null });
    return true;
  }

  function press(e: MouseEvent) {
    if (!e.isTrusted || e.button || e.target === ui.host || !getSelection()?.isCollapsed) return;
    // A link in a highlight stays a link.
    if (e.target instanceof Element && e.target.closest('a[href], button, input, textarea, select, summary, label, [role="button"], [contenteditable]')) return;
    const hit = CSS.highlights.highlightsFromPoint(e.clientX, e.clientY).flatMap(({ highlight, ranges }) => (highlight ? ranges : []));
    const mark = marks.findLast((other) => isShown(other) && !!other.range && hit.includes(other.range));
    if (mark) edit(mark, 'color');
  }

  function listen(signal: AbortSignal) {
    /** Where the button or finger went down, until it comes up. */
    let held: PointerEvent | null = null;
    /** The selection is the person's own. A page can make one too, and bring the bar under the pointer. */
    let own = false;
    let settled: ReturnType<typeof setTimeout> | undefined;
    const soon = (ms: number) => {
      clearTimeout(settled);
      settled = setTimeout(() => own && !held && offer(), ms);
    };
    const isOurs = (e: Event) => e.target === ui.host;
    const isNear = (a: PointerEvent, b: PointerEvent) => Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) < 3;
    const early = { capture: true, passive: true, signal };
    addEventListener(
      'pointerdown',
      (e: PointerEvent) => {
        if (!e.isTrusted || isOurs(e)) return;
        own = e.shiftKey;
        held = e;
        ui.hideBar();
        if (!complaining) ui.say(null);
      },
      early,
    );
    // Pressing twice selects a word.
    addEventListener('mousedown', (e: MouseEvent) => (own ||= e.isTrusted && !isOurs(e) && e.detail > 1), early);
    for (const type of ['pointerup', 'pointercancel'] as const)
      addEventListener(
        type,
        (e: PointerEvent) => {
          if (!e.isTrusted || !held) return;
          // By dragging, or with a finger that rests on a word.
          own ||= !isNear(e, held) || (held.pointerType !== 'mouse' && e.timeStamp - held.timeStamp > RESTS);
          held = null;
          soon(0);
        },
        early,
      );
    addEventListener('keydown', (e: KeyboardEvent) => (own ||= e.isTrusted && !isOurs(e) && (e.shiftKey ? /^(Arrow|Home|End|Page)/.test(e.key) : (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a')), early);
    document.addEventListener('selectionchange', () => soon(SETTLED), { signal });
    addEventListener('click', press, early);
    addEventListener('keydown', (e: KeyboardEvent) => e.key === 'Escape' && !isOurs(e) && (ui.hideBar(), ui.say(null)), early);

    let frame = 0;
    const moved = () => {
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        ui.place();
      });
    };
    addEventListener('scroll', moved, early);
    addEventListener('resize', moved, early);

    navigation.addEventListener('currententrychange', isOver, { signal });
    addEventListener('pagehide', () => ui.editing && void save(ui.editing), { signal });
    const changes = new MutationObserver(() => {
      ui.recover();
      look();
    });
    changes.observe(document.documentElement, { childList: true, characterData: true, subtree: true, attributeFilter: ['open'] });
    signal.addEventListener('abort', () => {
      changes.disconnect();
      clearTimeout(settled);
      cancelAnimationFrame(frame);
    });
  }

  function stop() {
    ui.closeEditor();
    ui.hideBar();
    ui.say(null);
    on?.ends.abort();
    on = null;
    marks = unsaved();
    paint();
  }

  /** End without a word, unless something was not saved. */
  function giveWay() {
    if (replaced || chrome.runtime?.id) return;
    replaced = true;
    on?.ends.abort();
    on = null;
    ui.closeEditor();
    ui.hideBar();
    ui.say(null);
    marks = marks.filter((mark) => mark.fate === 'keep' && !isStored(mark));
    for (const mark of marks) mark.problem = { ok: false, why: 'cut-off', message: '' };
    if (!complain()) ui.remove();
    warn();
  }

  function letGo(mark: Mark) {
    forget(mark);
    if (!complain()) ui.remove();
  }

  /** Begin with this page, or look again at what Doppio has for it. */
  async function start() {
    const address = location.href;
    if (!on || pageKey(on.address) !== pageKey(address)) {
      on = { address, ends: new AbortController() };
      listen(on.ends.signal);
      ui.say(null);
    }
    const now = on;
    // What is saved while the list is on its way may be newer than the list.
    const old = new Map(marks.filter(isStored).map((mark) => [mark, mark.kept]));
    const isOld = (mark: Mark) => isStored(mark) && old.get(mark) === mark.kept;
    const list = await request({ kind: 'list', address });
    if (on !== now) return;
    if (!list.ok) {
      if (!complain()) ui.say({ text: `The highlights you have on this page could not be loaded. ${wordsFor(list)}`, words: null, press: ['Try again', () => (ui.say(null), void start())] });
      return;
    }
    if (!marks.some(isHere)) ink = list.ink;
    const there = new Map(list.highlights.filter((h) => !gone.has(h.id)).map((h) => [h.id, h]));
    marks = marks.filter((mark) => there.has(mark.id) || !isOld(mark));
    for (const mark of marks) {
      const h = there.get(mark.id);
      if (h && isOld(mark)) follow(mark, h);
      there.delete(mark.id);
    }
    marks = [...marks, ...[...there.values()].map((h) => markOf(address, h))].sort((a, b) => (a.id < b.id ? -1 : 1));
    find();
  }

  /** Highlight the selection, or open the highlight that it is in. False when this page is not highlighted. */
  function shortcut(): boolean {
    if (isOver()) return false;
    if (ui.editing) return true;
    const mark = here();
    if (mark) edit(mark, 'note');
    else if (selected()?.collapsed ?? true) ui.say({ text: 'Select the words to highlight first.', words: null });
    else highlight(ink);
    return true;
  }

  document.addEventListener(REPLACED, giveWay);
  return {
    start,
    obey(order: Order) {
      if (typeof order === 'string') return order === 'stop' ? stop() : shortcut();
      const mark = marks.find((m) => m.slot === order.retry);
      if (!mark || replaced || !isHere(mark)) return false;
      if (!mark.sending && mark.problem?.queued && ui.editing !== mark) void save(mark, !mark.kept);
      return true;
    },
  };
}

declare global {
  /** The one of this page. Chrome runs the script again at every press of the button. */
  var doppioHighlighter: ReturnType<typeof createHighlighter> | undefined;
}

if (!globalThis.doppioHighlighter) {
  // One that an update of the extension cut off can do nothing any more. The page can send this too, but only such a one listens.
  document.dispatchEvent(new Event(REPLACED));
  const highlighter = createHighlighter();
  globalThis.doppioHighlighter = highlighter;
  chrome.runtime.onMessage.addListener((order, _sender, reply) => {
    reply(highlighter.obey(order as Order));
    return undefined;
  });
}
void globalThis.doppioHighlighter.start();
