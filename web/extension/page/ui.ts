import { COLORS, type HighlightColor } from '../../src/api/types.ts';
import { pressOutside } from '../../src/ui/outside.ts';
import css from './highlighter.css?inline';
import { wordsFor, type Mark } from './marks.ts';

type Child = Node | string;
/** The page may forbid markup that comes as text, so every element is made on its own. */
function h<K extends keyof HTMLElementTagNameMap>(tag: K, attributes: Record<string, string>, ...children: Child[]): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) el.setAttribute(name, value);
  el.append(...children);
  return el;
}

/** A button that only a person can press. The page can make up a click, but not a trusted one. */
function button(attributes: Record<string, string>, label: string, press: () => void): HTMLButtonElement {
  const el = h('button', { type: 'button', ...attributes }, label);
  el.addEventListener('click', (e) => e.isTrusted && press());
  return el;
}

export interface Notice {
  text: string;
  /** What it is about. Without them it is at the bottom of the window. */
  words: Range | null;
  /** A button, and what it does. */
  press?: [label: string, run: () => void];
}

interface Pressed {
  ink(color: HighlightColor): void;
  note(): void;
  stop(): void;
  color(mark: Mark, color: HighlightColor): void;
  /** The text in the editor changed. */
  type(mark: Mark, note: string): void;
  /** The person went elsewhere, and what was typed should be stored. */
  leave(mark: Mark): void;
  closed(mark: Mark): void;
  delete(mark: Mark): void;
  open(mark: Mark): void;
}

/** What the page would otherwise take for its own, such as a letter that is a shortcut there. */
const PRIVATE = ['keydown', 'keyup', 'keypress', 'beforeinput', 'input', 'change', 'paste', 'copy', 'cut', 'click', 'dblclick', 'auxclick', 'contextmenu', 'mousedown', 'mouseup', 'pointerdown', 'pointerup', 'touchstart', 'touchend', 'focusin', 'focusout'];
const QUOTE_SHOWN = 160;
const EDGE = 8;
const within = (low: number, value: number, high: number) => Math.max(low, Math.min(value, high));

export function createUi(pressed: Pressed) {
  const host = document.createElement('doppio-highlighter');
  const root = host.attachShadow({ mode: 'closed' });
  // The page's policy for styles does not apply to a sheet that a script made.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(css);
  root.adoptedStyleSheets = [sheet];
  for (const type of PRIVATE) root.addEventListener(type, (e) => e.stopPropagation());

  const said = h('p', { class: 'sr', role: 'status' });
  const bar = h(
    'div',
    { class: 'bar', popover: 'manual', role: 'toolbar', 'aria-label': 'Highlight the selection' },
    ...COLORS.map((c) => button({ class: 'swatch', 'data-ink': c, 'aria-label': `Highlight ${c}`, title: c }, '', () => pressed.ink(c))),
    button({}, 'Note', pressed.note),
    button({ 'aria-label': 'Stop highlighting on this page', title: 'Stop highlighting on this page' }, 'Stop', pressed.stop),
  );
  // A press would otherwise take the selection away.
  bar.addEventListener('mousedown', (e) => e.preventDefault());

  const text = h('p', { role: 'alert' });
  let press = () => {};
  const action = button({}, '', () => press());
  const notice = h('div', { class: 'notice', popover: 'manual', role: 'group', 'aria-label': 'Doppio' }, text, action, button({}, 'Close', () => say(null)));

  const quote = h('blockquote', { dir: 'auto' });
  const inks = COLORS.map((c) => h('input', { type: 'radio', name: 'ink', class: 'swatch', 'data-ink': c, 'aria-label': c, title: c }));
  const note = h('div', { class: 'note' });
  let area: HTMLTextAreaElement | null = null;
  const hint = h('p', { class: 'hint', role: 'status' });
  const problem = h('p', { class: 'problem', role: 'alert' });
  const editor = h(
    'dialog',
    { class: 'editor', 'aria-label': 'Edit highlight' },
    quote,
    h('fieldset', { role: 'radiogroup', 'aria-label': 'Color' }, ...inks),
    note,
    problem,
    hint,
    h('div', { class: 'row' }, button({}, 'Open in Doppio', () => editing && pressed.open(editing)), button({}, 'Delete', () => editing && pressed.delete(editing)), button({ class: 'done' }, 'Done', () => editor.close())),
  );
  root.append(said, bar, notice, editor);

  let editing: Mark | null = null;
  inks.forEach((el, i) => el.addEventListener('change', (e) => e.isTrusted && editing && pressed.color(editing, COLORS[i]!)));
  /** Escape also ends the choice of an input method, and is not for us then. */
  const escape = (e: KeyboardEvent) => e.key === 'Escape' && !e.isComposing && editor.close();
  /**
   * The note has a document of its own. In the one of the page, the page could read and change what is
   * typed with `execCommand`, `find` and the selection, and see every key. A frame in a closed shadow
   * root is not in `window.frames`, so the page has no way to it.
   */
  function openNote() {
    const frame = h('iframe', { title: 'Note' });
    note.replaceChildren('Note', frame);
    const inner = frame.contentDocument;
    note.hidden = !inner;
    if (!inner) return;
    const own = new (frame.contentWindow as Window & typeof globalThis).CSSStyleSheet();
    own.replaceSync(css);
    inner.adoptedStyleSheets = [own];
    const field = h('textarea', { dir: 'auto', 'aria-label': 'Note', placeholder: 'Why this matters' });
    field.addEventListener('input', () => editing && pressed.type(editing, field.value));
    field.addEventListener('blur', () => editing && pressed.leave(editing));
    field.addEventListener('keydown', escape);
    inner.body.append(field);
    area = field;
  }
  editor.addEventListener('close', () => {
    const mark = editing;
    editing = null;
    beside.delete(editor);
    area = null;
    note.replaceChildren();
    if (mark) pressed.closed(mark);
  });
  // The page may keep the browser from closing it.
  editor.addEventListener('keydown', escape);
  pressOutside(() => editor.close())(editor);

  /** What is open, and the words it belongs to. */
  const beside = new Map<HTMLElement, Range | null>();
  /** Next to its words where there is room, and in view in any case. */
  function put(el: HTMLElement, words: Range | null) {
    const at = words?.getBoundingClientRect() ?? new DOMRect(innerWidth / 2, innerHeight, 0, 0);
    const { width, height } = el.getBoundingClientRect();
    const tops = [at.top - height - 10, at.bottom + 10];
    if (el !== bar) tops.reverse();
    const fits = (top: number) => top >= EDGE && top + height <= innerHeight - EDGE;
    el.style.top = `${tops.find(fits) ?? within(EDGE, tops[0]!, innerHeight - height - EDGE)}px`;
    el.style.left = `${within(EDGE, at.left + at.width / 2 - width / 2, document.documentElement.clientWidth - width - EDGE)}px`;
    if (el === bar) el.style.visibility = at.bottom < 0 || at.top > innerHeight ? 'hidden' : 'visible';
  }
  /** Follow the words when the page scrolls or changes its size. */
  const place = () => beside.forEach((words, el) => put(el, words));
  function open(el: HTMLElement, words: Range | null) {
    attach(words);
    host.style.setProperty('--unzoom', String(1 / document.documentElement.currentCSSZoom));
    beside.set(el, words);
    if (el === editor) editor.showModal();
    else el.showPopover();
    put(el, words);
  }
  function close(el: HTMLElement) {
    if (beside.delete(el)) el.hidePopover();
  }

  /**
   * Some pages throw out what they did not put there. While a page shows a modal dialog, only what is
   * in the dialog can be pressed. Moving the element would empty the note, so an open editor stays.
   */
  function attach(words: Range | null) {
    if (editing && host.isConnected) return;
    const at = words?.startContainer;
    const modal = (at instanceof Element ? at : at?.parentElement)?.closest('dialog:modal') ?? [...document.querySelectorAll('dialog:modal')].at(-1);
    const home = modal ?? document.documentElement;
    if (host.parentNode === home) return;
    home.append(host);
    for (const el of beside.keys()) if (el !== editor) el.showPopover();
  }

  function say(now: Notice | null) {
    if (!now) return close(notice);
    [action.textContent, press] = now.press ?? ['', () => {}];
    action.hidden = !now.press;
    text.textContent = now.text;
    open(notice, now.words);
  }

  function show(mark: Mark) {
    quote.textContent = mark.quote.length > QUOTE_SHOWN ? `${mark.quote.slice(0, QUOTE_SHOWN)}…` : mark.quote;
    inks.forEach((el, i) => (el.checked = COLORS[i] === mark.color));
    if (area && area.value !== mark.note) area.value = mark.note;
    problem.textContent = mark.problem ? `Not saved. ${wordsFor(mark.problem)}` : '';
    hint.textContent = mark.late ? LATE : mark.merged ? MERGED : mark.kept && !mark.kept.around ? UNPLACED : area ? '' : NO_NOTE;
  }

  attach(null);
  return {
    host,
    place,
    say,
    get editing() {
      return editing;
    },
    /** For a screen reader. */
    tell(what: string) {
      said.textContent = what;
    },
    showBar: (selected: Range) => open(bar, selected),
    hideBar: () => close(bar),
    edit(mark: Mark, start: 'note' | 'color') {
      close(bar);
      close(notice);
      attach(mark.range);
      editing = mark;
      openNote();
      show(mark);
      open(editor, mark.range);
      ((start === 'note' && area) || inks.find((el) => el.checked))?.focus();
    },
    /** The page can take the element away or hide what it is in, and then the browser does not say that the editor closed. An open one that nobody sees would block the page. */
    recover() {
      if (editing && !(editor.matches(':modal') && editor.checkVisibility())) editor.close();
    },
    /** This highlight changed. */
    refresh: (mark: Mark) => mark === editing && show(mark),
    closeEditor: () => editor.close(),
    remove: () => host.remove(),
  };
}

export const LATE = 'Not saved yet.';
const NO_NOTE = 'This site does not let a note be written here. You can write it in Doppio.';
export const MERGED = 'This note was also changed elsewhere. Both texts are kept.';
export const UNPLACED = 'Kept in Doppio, but its copy of this page does not have these words. It lists the highlight without a place.';
