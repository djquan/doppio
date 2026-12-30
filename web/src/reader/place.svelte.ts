import { onMount, tick, untrack } from 'svelte';
import type { Document, ReadingPosition } from '../api/types.ts';
import { scanPage } from '../lib/scan.ts';
import type { Span } from './anchor.ts';

/**
 * What shows the words of an article: its text, or the pages of a PDF. An offset is a position in
 * the text and means the same in both. A height is a distance from the top of the screen.
 */
export interface Surface {
  topOf(offset: number): number | null;
  offsetAt(y: number): number | null;
  spanOf(range: Range): Span | null;
  /** Have the words at this offset there, before a highlight on them is looked for. */
  ready(offset: number): Promise<void>;
  /** The height of the first words of each highlight. */
  tops(): Map<string, number | null>;
  /** What keeps its place on the screen when every line moves, from the first to the last. */
  landmarks(): Element[];
  /** On to the next paragraph, or back. */
  step(delta: 1 | -1): void;
}

interface Reading {
  /** None while the words are on their way. */
  surface: () => Surface | undefined;
  doc: () => Document | undefined;
  contentId: () => number | undefined;
  /** How long the text is. */
  length: () => number;
  /** A document without words has one position per printed page. */
  scanPages: () => number;
  /** Something that is another when every line has moved. */
  layout: () => string;
  /** Go to the highlight that the article was opened for, if there is one. */
  toHighlight: () => Promise<boolean>;
  save: (progress: number, position?: ReadingPosition) => Promise<boolean>;
}

/** Below the bar at the top. */
const TOP = 72;
/** The line a person is about at, a third down the screen. */
const eyes = () => innerHeight / 3;

const isFar = (note: Element) => !note.isConnected || Math.abs(note.getBoundingClientRect().top) > 2 * innerHeight;

/** The last of these elements that starts above this height, or -1. */
export function lastAbove(parts: Element[], y: number): number {
  let [from, to] = [0, parts.length];
  while (from < to) {
    const mid = (from + to) >> 1;
    if (parts[mid]!.getBoundingClientRect().top <= y) from = mid + 1;
    else to = mid;
  }
  return from - 1;
}

/**
 * Where a person is in an article. It is noted as they scroll, because when they leave, the page is
 * gone before their place is saved.
 */
export function keepPlace(on: Reading) {
  /** A character offset or, in a scan, a zero-based page. Null at the very top. */
  let offset: number | null = null;
  let ended = false;
  /** The same as something on the screen, to hold on to when every line moves. */
  let line: { block: Element; part: number; past: number; y: number } | null = null;
  /** The layout that `line` was noted in. */
  let laidOut = '';
  /** Where to go once the other surface is there. */
  let awaited: number | null = null;
  /** Where the page was scrolled to by going there. That is not a move, so the place stays what it was. */
  let landed: number | null = null;
  let opened = false;
  let furthest: number | null = null;
  let currentPart = 0;
  /** What was saved last. In a book it starts as the place where the book opened. */
  let saved = -1;
  let savedOffset: number | null = null;
  let observed: ReadingPosition | null | undefined;
  let update = $state.raw<ReadingPosition | null>(null);
  let writing: { progress: number; offset: number | null } | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** A person followed a link to a note at the end, and may want to go back to where it was. */
  let detour = $state.raw<{ link: HTMLElement; top: number; note: Element } | null>(null);

  /**
   * Books and PDFs follow a person backwards, by character in text or by printed page in a scan.
   * An article keeps the furthest percentage and an independent passage.
   */
  const units = () => on.scanPages() || on.length();
  const byPlace = () => on.doc()?.kind !== 'article' && units() > 0;
  /** Progress that is worth saving: a fiftieth, or in something long about a minute of reading. */
  const stepOf = (doc: Document) => on.scanPages() ? 0 : Math.min(0.02, 200 / Math.max(1, doc.word_count));
  const now = () => (ended ? 1 : (offset ?? 0) / units());
  const lowest = () => document.documentElement.scrollHeight - innerHeight;
  const moved = () => laidOut !== '' && laidOut !== on.layout();

  function note() {
    const surface = on.surface();
    // The browser scrolls by itself while every line moves. The place from before is still to be restored.
    if (!surface || moved()) return;
    const y = eyes();
    const parts = scrollY > 0 ? surface.landmarks() : [];
    const index = lastAbove(parts, y);
    const block = parts[index];
    const box = block?.getBoundingClientRect();
    line = block && box ? { block, part: Math.min(1, (y - box.top) / box.height), past: Math.max(0, y - box.bottom), y } : null;
    if (scrollY === landed) return;
    landed = null;
    ended = scrollY >= lowest() - 2;
    offset = scrollY <= 0 ? null : on.scanPages() ? Math.max(0, index) : surface.offsetAt(y);
  }
  function here(): number | null {
    note();
    return offset;
  }
  function show(at: number, y: number) {
    const top = on.surface()?.topOf(at);
    if (top != null) scrollBy({ top: top - y, behavior: 'instant' });
  }

  /** Unfolding a phone, turning it or changing the size of the text moves every line. The noted one stays. */
  function resized() {
    const changed = moved();
    laidOut = on.layout();
    if (!changed) return;
    // A keyboard closing or a font settling can clamp a preview to a new end of the page.
    if (landed !== null) landed = scrollY;
    if (!line?.block.isConnected) return note();
    const at = line.block.getBoundingClientRect();
    const by = at.top + at.height * line.part + line.past - Math.min(line.y, eyes());
    if (Math.abs(by) > 2) {
      scrollBy(0, by);
      if (landed !== null) landed = scrollY;
    }
  }

  /** Before another surface takes over. */
  function leave() {
    const at = on.surface() ? here() : awaited;
    save();
    awaited = offset = at;
    detour = line = landed = null;
  }
  function arrive() {
    if (awaited === null) return;
    if (byPlace()) saved = awaited / units();
    show(awaited, eyes());
    landed = scrollY;
    awaited = null;
  }
  $effect(() => {
    if (on.surface()) untrack(arrive);
  });

  async function open() {
    await tick();
    const doc = on.doc();
    if (!doc || !on.surface()) return;
    const highlight = await on.toHighlight();
    if (!highlight && doc.progress > 0) {
      const at = doc.reading_position;
      const count = on.scanPages();
      if (count && doc.progress < 1) {
        const index = scanPage(doc.progress, count);
        const sheet = on.surface()?.landmarks()[index];
        if (index && sheet) scrollBy({ top: sheet.getBoundingClientRect().top - TOP, behavior: 'instant' });
      } else if (byPlace() && doc.progress < 1) show(Math.floor(doc.progress * on.length()), eyes());
      else if (!byPlace() && doc.progress < 0.97) {
        if (at && at.content_id === on.contentId() && at.offset >= 0 && at.offset < on.length()) show(at.offset, eyes());
        else if (doc.progress > stepOf(doc)) scrollTo(0, doc.progress * lowest());
      }
    }
    // Opening a passage or highlight on a different screen must not count as reading farther.
    laidOut = on.layout();
    note();
    // At the top there was no jump. A first scroll during font loading belongs to the reader.
    landed = scrollY > 0 ? scrollY : null;
    savedOffset = offset;
    saved = byPlace() ? Math.round(now() * 1e5) / 1e5 : doc.progress;
  }
  $effect(() => {
    if (opened || !on.doc() || !on.surface()) return;
    opened = true;
    void open();
  });

  // The article can stay open while someone reads on a second screen. Never scroll it on sync.
  $effect(() => {
    const doc = on.doc();
    const contentId = on.contentId();
    const next = doc?.reading_position ?? null;
    const before = observed;
    observed = next;
    if (!doc || doc.kind !== 'article' || !next || next.content_id !== contentId || doc.progress >= 0.97) {
      update = null;
      return;
    }
    if (!opened || before === undefined || (before?.content_id === next.content_id && before.offset === next.offset)) return;
    untrack(() => {
      update = null;
      if (next.offset === writing?.offset || next.offset === savedOffset || next.offset < 0 || next.offset >= on.length()) return;
      const top = on.surface()?.topOf(next.offset);
      if (top != null && (top < TOP || top > innerHeight - TOP)) update = next;
    });
  });

  function resumeUpdate() {
    const at = update;
    update = null;
    const doc = on.doc();
    if (!at || !doc || at.content_id !== on.contentId() || doc.reading_position?.offset !== at.offset) return;
    clearTimeout(timer);
    furthest = null;
    show(at.offset, eyes());
    note();
    landed = scrollY;
    savedOffset = at.offset;
    saved = doc.progress;
  }

  function scrolled() {
    if (!on.surface()) return;
    note();
    // While every line moves, the note is elsewhere until the page went back to it.
    if (detour && !moved() && isFar(detour.note)) detour = null;
    if (lowest() <= 0 || detour || landed !== null) return;
    currentPart = Math.min(1, scrollY / lowest());
    furthest = Math.max(furthest ?? 0, currentPart);
    clearTimeout(timer);
    timer = setTimeout(save, 1500);
  }
  async function save() {
    const doc = on.doc();
    if (!doc || !opened || detour || furthest === null || doc.content_id !== on.contentId()) return;
    const rounded = Math.round((byPlace() ? now() : furthest) * 1e5) / 1e5;
    // Another device may have read on since this one was looked at, so a book counts from `saved`.
    const last = writing?.progress ?? saved;
    const previousOffset = writing ? writing.offset : savedOffset;
    const [before, done] = byPlace() ? [last, 1] : [Math.max(last, doc.progress), 0.98];
    const advanced = rounded !== before && (writing || rounded !== doc.progress) && (byPlace() || rounded > before) &&
      (Math.abs(rounded - before) >= stepOf(doc) || rounded >= done);
    const position = !byPlace() && offset !== null && offset >= 0 && offset < on.length() && doc.content_id > 0
      ? { content_id: doc.content_id, offset } : undefined;
    // In an unfinished article, returning to an earlier paragraph moves the bookmark only.
    const reread = position && previousOffset !== null && before === last && before < 0.97 &&
      Math.abs(position.offset - previousOffset) >= stepOf(doc) * on.length();
    if (!advanced && !reread) return;
    // Leaving and hiding the tab can both fire during a write. Only a committed write counts.
    const attempt = { progress: advanced ? rounded : before, offset };
    writing = attempt;
    // Keep the local high point, but date only this visit's progress with the new bookmark.
    const report = advanced ? rounded : Math.max(0.00001, Math.round(currentPart * 1e5) / 1e5);
    if (await on.save(report, position)) {
      saved = attempt.progress;
      savedOffset = attempt.offset;
    }
    if (writing === attempt) writing = undefined;
  }
  onMount(() => {
    scrollTo(0, 0);
    const hidden = () => document.visibilityState === 'hidden' && save();
    document.addEventListener('visibilitychange', hidden);
    return () => {
      document.removeEventListener('visibilitychange', hidden);
      clearTimeout(timer);
      save();
    };
  });

  /** Follow a link inside the article. A link back to where the detour began ends it. */
  function follow(link: HTMLElement, target: Element) {
    if (detour && target.contains(detour.link)) return comeBack();
    // A click can arrive before the browser reports the scroll that brought the link into view.
    if (!detour) scrolled();
    save();
    const from = detour ?? { link, top: link.getBoundingClientRect().top };
    scrollBy({ top: target.getBoundingClientRect().top - TOP, behavior: 'instant' });
    detour = { ...from, note: target };
  }
  function comeBack() {
    if (!detour) return;
    const { link, top } = detour;
    scrollBy({ top: link.getBoundingClientRect().top - top, behavior: 'instant' });
    detour = null;
    link.focus({ preventScroll: true });
  }
  function goTo(at: number) {
    detour = null;
    show(at, TOP);
  }

  /** Looking up a passage should not mark a book finished. Save again when the reader scrolls. */
  function preview(range: Range) {
    const box = range.getClientRects()[0];
    if (!box) return;
    const pane = range.startContainer.parentElement?.closest('pre, table');
    if (pane) {
      const rect = pane.getBoundingClientRect();
      if (box.left < rect.left || box.right > rect.right) pane.scrollLeft += box.left - rect.left - 12;
    }
    const height = window.visualViewport?.height ?? innerHeight;
    if (box.top >= TOP && box.bottom < height - TOP) return;
    scrollBy({ top: box.top - Math.max(TOP, height / 3), behavior: 'instant' });
    landed = scrollY;
  }

  return {
    get updated() {
      return update !== null;
    },
    dismissUpdate() { update = null; },
    resumeUpdate,
    get detour() {
      return detour !== null;
    },
    here,
    resized,
    leave,
    scrolled,
    follow,
    comeBack,
    goTo,
    preview,
  };
}
