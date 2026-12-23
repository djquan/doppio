<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { fromStore } from 'svelte/store';
  import type { Document, FilePage, Highlight, HighlightColor, Location, Subscription } from '../api/types.ts';
  import { layout } from '../app/layout.svelte.ts';
  import { live, type Live } from '../app/live.svelte.ts';
  import { offer } from '../app/keyctx.ts';
  import { lastInk, reading, readsAsPages, rememberAsPages, rememberInk, setReading, stepReading } from '../app/prefs.ts';
  import { patientFetch } from '../app/identity.ts';
  import { canGoBack, go, hrefFor } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { nameOf } from '../lib/feeds.ts';
  import { ago, fullDate, plural, readingTime, siteOf } from '../lib/format.ts';
  import type { ContentRow } from '../replica/db.ts';
  import { allDocumentTags, allTags, findDocument, highlightsOf } from '../replica/queries.ts';
  import { settle } from '../api/client.ts';
  import { ensureContent, ensurePages } from '../sync/content.ts';
  import { noticeFor, type Download } from '../reader/notice.ts';
  import { anchorFor, blockOf, blockSpan, blocksOf, paintMarks, rangeAt, resolveSpan, spanOfRange, type Placement, type Span } from '../reader/anchor.ts';
  import { headingAt, headingsOf, type Heading } from '../reader/contents.ts';
  import { change, changeAndSay } from './change.ts';
  import { neighbours, type Neighbours, type Queue } from './queue.svelte.ts';
  import { markArticles, moveArticle } from './triage.ts';
  import Appearance from './Appearance.svelte';
  import Contents from './Contents.svelte';
  import HighlightEditor from './HighlightEditor.svelte';
  import Icon from './Icon.svelte';
  import MarginNotes from './MarginNotes.svelte';
  import MarginSheet from './MarginSheet.svelte';
  import Pages from './Pages.svelte';
  import ReaderBar from './ReaderBar.svelte';
  import SelectionBar from './SelectionBar.svelte';
  import TagEditor from './TagEditor.svelte';

  interface Props {
    id: string;
    highlight?: string;
    /** The list this article was opened from. */
    queue: Queue | null;
    /** The address of the screen it was opened from. */
    from?: string;
    /** Is that screen on show too? */
    beside: boolean;
  }
  let { id, highlight: focusHighlight, queue, from, beside }: Props = $props();

  const doc = live(() => id, (r, i) => findDocument(r.db, i), undefined as Document | undefined);
  const hls = live(() => id, (r, i) => highlightsOf(r.db, i), [] as Highlight[]);
  /** The text of a book is long and does not change, so it is read again only once the article has another one. */
  const content: Live<ContentRow | undefined> = live(
    () => id,
    async (r, i) => {
      const have = untrack(() => content.value);
      return have && have.content_id === (await findDocument(r.db, i))?.content_id ? have : r.db.get('content', i);
    },
    undefined,
  );
  const feed = live(() => doc.value?.subscription_id, async (r, s) => (s ? r.db.get('subscriptions', s) : undefined), undefined as Subscription | undefined);
  let tagging = $state(false);
  const docTags = live(() => tagging, async (r, on) => (on ? allDocumentTags(r.db) : []), [] as string[]);
  const hlTags = live(() => !!editing, async (r, on) => (on ? allTags(r.db) : []), [] as string[]);

  // svelte-ignore state_referenced_locally
  queue?.open(id);
  const around = live(() => id, async (r, i) => (queue ? neighbours(r.db, queue, i) : null), null as Neighbours | null);
  const near = $derived(queue ? (around.value ?? {}) : null);
  let sheet = $state.raw<DOMRect | null>(null);
  let appearance = $state.raw<DOMRect | null>(null);
  const prefs = fromStore(reading);

  let root = $state<HTMLElement>();
  let bodyEl = $state<HTMLElement>();
  let titleEl = $state<HTMLElement>();
  let marginEl = $state<HTMLElement>();
  let columnEl = $state<HTMLElement>();
  /** The space beside the text can hold the highlights. The text itself never makes room for them. */
  let margins = $state(false);
  let narrow = $state(false);
  /** The article has its buttons at the bottom, where a thumb is. */
  const below = $derived(layout.touch || narrow);
  let rendered = $state(0);
  let download = $state<Download>('loading');
  let offline = $state(false);
  let retrying = $state(false);
  let unplaced = $state(new Set<string>());
  let placedTops = $state<{ highlight: Highlight; top: number }[]>([]);
  let articleHeight = $state(0);
  let sel = $state<{ span: Span; rect: DOMRect } | null>(null);
  let editing = $state<{ id: string; rect: DOMRect | null; focusNote: boolean } | null>(null);
  let focusedBlock = $state<Element | null>(null);
  let origin: Location | null = null;

  const d = $derived(doc.value);
  const row = $derived(content.value);

  // A PDF can be read as text, or as the pages that were printed. Both have the same words, so a
  // highlight, a chapter and the place a person is at mean the same in either.
  // svelte-ignore state_referenced_locally
  let asPages = $state(readsAsPages(id));
  let pages = $state.raw<{ of: number; list: FilePage[] } | null>(null);
  let pagesView = $state<Pages>();
  let noPages = $state<'offline' | 'missing' | null>(null);
  /** Pictures of pages and no words on them. */
  const scan = $derived(d?.kind === 'pdf' && d.content_state === 'ready' && row !== undefined && !row.html.trim());
  const paged = $derived(d?.kind === 'pdf' && (asPages || scan));
  const notice = $derived(d ? noticeFor(d, row?.html, download, offline, paged ? (noPages ?? 'shown') : null) : null);
  const synced = $derived(app.status.lastSyncedAt);
  let pagesAsked = '';
  $effect(() => {
    const body = row;
    const [r, e] = [app.replica, app.engine];
    const key = `${body?.content_id}:${synced}`;
    const here = () => untrack(() => pages?.of) === body?.content_id;
    if (!paged || !body || !r || !e || key === pagesAsked || here()) return;
    pagesAsked = key;
    void ensurePages(r, e.api, body).then((got) => {
      if (here()) return;
      noPages = typeof got === 'string' ? got : null;
      if (typeof got !== 'string') pages = { of: body.content_id, list: got };
    });
  });

  $effect(() => {
    if (d && !origin) origin = d.location;
  });

  // A save that found the page already here has another id. Move to it.
  $effect(() => {
    if (!d || d.id === id) return;
    queue?.rename(id, d.id);
    go(hrefFor({ name: 'read', id: d.id, highlight: focusHighlight }), { replace: true });
  });

  $effect(() => {
    const t = d?.title;
    if (t) document.title = `${t} - Doppio`;
    return () => void (document.title = 'Doppio');
  });

  $effect(() => {
    const { phase } = app.status;
    if (phase !== 'syncing') offline = phase === 'offline';
  });

  // Fetch the body when the replica does not hold the current one, and again after a sync gets
  // through if the server could not be reached before.
  let asked = '';
  let askedAfter: number | null = null;
  $effect(() => {
    const cur = d;
    const r = app.replica;
    const e = app.engine;
    if (!cur || !r || !e || cur.content_state === 'none') return;
    const key = `${cur.id}:${cur.content_id}:${cur.content_state}`;
    if (key === asked && (synced === askedAfter || untrack(() => download) !== 'offline')) return;
    asked = key;
    askedAfter = synced;
    download = 'loading';
    void ensureContent(r, e.api, cur, { fetchImage: patientFetch }).then((got) => {
      if (asked === key && typeof got === 'string') download = got;
    });
  });

  // Have the next article here before it is asked for.
  let ahead = '';
  $effect(() => {
    const next = near?.next;
    if (!next || !rendered || ahead === next.id || !app.replica || !app.engine || next.content_state === 'none') return;
    ahead = next.id;
    void ensureContent(app.replica, app.engine.api, next, { fetchImage: patientFetch });
  });

  async function tryAgain() {
    const e = app.engine;
    if (!e || !d) return;
    retrying = true;
    const res = await settle<Document>(e.api.POST('/api/v1/documents/{id}/refetch', { params: { path: { id: d.id } } }));
    retrying = false;
    if (res.ok) void e.cycle({ force: true });
    else toast(res.failure.status === 'network' ? 'The server cannot be reached. Try again later.' : `The server could not try again: ${res.failure.message}`);
  }

  // Mark seen once per open.
  let markedSeen = false;
  $effect(() => {
    if (!d || markedSeen) return;
    markedSeen = true;
    const opened = d.id;
    if (!d.seen) void change((m) => m.setSeen([opened], true));
  });

  // The screen before took the focus with it, or the list beside it still has it. Keys that scroll
  // and screen readers go on from the title.
  $effect(() => {
    const active = document.activeElement;
    if (titleEl && (active === document.body || active?.closest('[data-pane]'))) titleEl.focus({ preventScroll: true });
  });

  let text = $state.raw('');
  let placements = $state.raw<Placement[]>([]);
  let headings = $state.raw<Heading[]>([]);
  let renderedKey = '';
  let renderedIn: HTMLElement | null = null;
  $effect(() => {
    const r = row;
    const el = bodyEl;
    if (!r || !el) return;
    const key = `${r.document_id}:${r.content_id}`;
    if (key === renderedKey && el === renderedIn) return;
    renderedKey = key;
    renderedIn = el;
    el.innerHTML = r.html;
    for (const a of el.querySelectorAll<HTMLAnchorElement>('a[href]')) {
      if (!a.getAttribute('href')!.startsWith('#')) {
        a.target = '_blank';
        a.rel = 'noopener noreferrer';
      }
    }
    blocks = blocksOf(el);
    text = el.textContent ?? '';
    headings = headingsOf(el);
    untrack(() => (rendered += 1));
  });

  let painted = '';
  $effect(() => {
    void rendered;
    const el = bodyEl;
    const r = row;
    const list = hls.value;
    if (!el || !r || rendered === 0) return;
    const found: Placement[] = [];
    const lost = new Set<string>();
    for (const h of list) {
      const span = resolveSpan(text, h, r.content_id);
      if (span) found.push({ id: h.id, ...span, color: h.color });
      else lost.add(h.id);
    }
    // To paint anew takes the focus and the selection away, so only when something moved or changed.
    const wanted = JSON.stringify([rendered, found]);
    if (wanted !== painted) {
      painted = wanted;
      paintMarks(el, found);
      placements = found;
    }
    unplaced = lost;
    void tick().then(measure);
  });

  function measure() {
    const el = bodyEl;
    const m = marginEl;
    if (!el || !m) return;
    const base = m.getBoundingClientRect().top;
    articleHeight = (surface() ?? el).getBoundingClientRect().bottom - base;
    const tops = new Map<string, number | null | undefined>();
    if (paged) for (const p of placements) tops.set(p.id, pagesView?.topOf(p.start));
    else for (const m of el.querySelectorAll<HTMLElement>('mark[data-hid][tabindex="0"]')) tops.set(m.dataset.hid!, m.getBoundingClientRect().top);
    placedTops = hls.value.flatMap((h) => {
      const top = tops.get(h.id);
      return top == null ? [] : [{ highlight: h, top: Math.max(0, top - base) }];
    });
  }

  /** The words on the line a person is about at, a third down the screen. */
  let line: { block: Element; part: number; past: number; y: number } | null = null;
  let blocks: Element[] = [];
  function noteLine() {
    const y = innerHeight / 3;
    const parts = paged ? (pagesView?.landmarks() ?? []) : blocks;
    let [from, to] = [0, scrollY > 0 ? parts.length : 0];
    while (from < to) {
      const mid = (from + to) >> 1;
      if (parts[mid]!.getBoundingClientRect().top <= y) from = mid + 1;
      else to = mid;
    }
    const block = parts[from - 1];
    if (!block) return void (line = null);
    const { top, bottom, height } = block.getBoundingClientRect();
    line = { block, part: Math.min(1, (y - top) / height), past: Math.max(0, y - bottom), y };
  }
  /** Unfolding a phone, turning it or changing the size of the text moves every line. This one stays. */
  function keepLine() {
    if (!line?.block.isConnected) return;
    const at = line.block.getBoundingClientRect();
    const y = Math.min(line.y, innerHeight / 3);
    const by = at.top + at.height * line.part + line.past - y;
    if (Math.abs(by) > 2) scrollBy(0, by);
  }

  onMount(() => scrollTo(0, 0));
  /** The layout that `line` was noted in. */
  let columnWidth = 0;
  let textSize = '';
  const layoutChanged = (column: HTMLElement, body: HTMLElement) => columnWidth > 0 && (columnWidth !== column.clientWidth || textSize !== getComputedStyle(body).fontSize);
  $effect(() => {
    const [reader, column, body] = [root, columnEl, bodyEl];
    if (!reader || !column || !body) return;
    const ro = new ResizeObserver(() => {
      const changed = layoutChanged(column, body);
      columnWidth = column.clientWidth;
      textSize = getComputedStyle(body).fontSize;
      narrow = reader.clientWidth < 520;
      margins = (reader.clientWidth - column.clientWidth) / 2 >= 224;
      if (changed) keepLine();
      measure();
    });
    for (const el of [reader, column, body]) ro.observe(el);
    return () => ro.disconnect();
  });

  /** Where the words of the article are on screen. */
  const surface = () => (paged ? pagesEl : bodyEl);
  let pagesEl = $state<HTMLElement>();

  /**
   * Where a person is, noted as they scroll. When they leave, the page is gone before their place
   * is saved, so nothing may be measured then.
   */
  let ended = false;
  let onPage: number | null = null;
  /** A change between text and pages is not a move, so the place stays what it was until the person scrolls. */
  let arrived: { offset: number; at: number } | null = null;
  function notePlace() {
    if (paged && !pagesView) return;
    // The browser scrolls by itself while every line moves. The place from before is still to be restored.
    if (columnEl && bodyEl && layoutChanged(columnEl, bodyEl)) return;
    noteLine();
    if (scrollY === arrived?.at) return;
    arrived = null;
    ended = scrollY >= document.documentElement.scrollHeight - innerHeight - 2;
    onPage = paged && scrollY > 0 ? (pagesView?.offsetAt(innerHeight / 3) ?? null) : null;
  }
  /** The noted place as a position in the text, or null at the very top. */
  function placeInText(): number | null {
    if (arrived) return arrived.offset;
    if (paged) return onPage;
    const span = line && renderedIn && blockSpan(renderedIn, line.block);
    return span ? Math.min(span.end - 1, Math.round(span.start + (span.end - span.start) * line!.part)) : null;
  }
  function hereInText(): number | null {
    notePlace();
    return placeInText();
  }
  /** Bring a position in the text to this height on the screen. */
  function showInText(offset: number, y: number) {
    const top = paged ? pagesView?.topOf(offset) : bodyEl && rangeAt(bodyEl, offset)?.getBoundingClientRect().top;
    if (top != null) scrollBy({ top: top - y, behavior: 'instant' });
  }

  async function togglePages() {
    if (d?.kind !== 'pdf' || scan) return;
    const at = paged && !pagesView ? awaited : hereInText();
    saveProgress();
    rememberAsPages(id, !asPages);
    detour = null;
    setBlock(null, 'mouse');
    awaited = onPage = at;
    arrived = line = null;
    asPages = !asPages;
    await tick();
    arrive();
  }
  /** Where to go once the pages, which may still have to come from the server, are there. */
  let awaited: number | null = null;
  function arrive() {
    if (awaited === null || (paged && !pagesView)) return;
    if (byText) saved = awaited / text.length;
    showInText(awaited, innerHeight / 3);
    arrived = { offset: awaited, at: scrollY };
    awaited = null;
    measure();
  }
  $effect(() => {
    if (pagesView) untrack(arrive);
  });

  // Progress: remember the furthest point, restore it, and jump to a highlight when asked.
  let restored = false;
  $effect(() => {
    void rendered;
    if (!rendered || restored || !d || (paged && !pagesView)) return;
    restored = true;
    void tick().then(async () => {
      const { progress } = d!;
      if (focusHighlight && placements.some((p) => p.id === focusHighlight)) await jump(focusHighlight, 'instant');
      else if (byText && progress > stepOf(d!) && progress < 1) showInText(Math.floor(progress * text.length), innerHeight / 3);
      else if (!byText && progress > stepOf(d!) && progress < 0.97) scrollTo(0, progress * (document.documentElement.scrollHeight - innerHeight));
      if (byText) {
        notePlace();
        saved = placeNow();
      }
    });
  });

  // Beside the highlights, the next one a person picks can be in the same article.
  let sought = untrack(() => focusHighlight);
  $effect(() => {
    if (!focusHighlight || focusHighlight === sought) return;
    sought = focusHighlight;
    untrack(() => void jump(focusHighlight!));
  });

  /**
   * In a book or a PDF, progress is where a person is in the text, whatever shows it, and also when
   * they went back. In an article it is the furthest they scrolled.
   */
  const byText = $derived(!!d && d.kind !== 'article' && text.length > 0);
  /** Progress that is worth saving: a fiftieth, or in something long about a minute of reading. */
  const stepOf = (doc: Document) => Math.min(0.02, 200 / Math.max(1, doc.word_count));
  let furthest = 0;
  /** What was saved last. In a book it starts as the place where the book opened. */
  let saved = -1;
  const placeNow = () => (ended ? 1 : (placeInText() ?? 0) / text.length);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  function onScroll() {
    if (paged && !pagesView) return;
    notePlace();
    const max = document.documentElement.scrollHeight - innerHeight;
    if (detour && Math.abs(scrollY - detour.landed) > 2 * innerHeight) detour = null;
    if (max <= 0 || detour) return;
    const p = Math.min(1, Math.max(0, scrollY / max));
    if (p > furthest) furthest = p;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveProgress, 1500);
    const picked = getSelection();
    if (sel && picked?.rangeCount) sel = { ...sel, rect: picked.getRangeAt(0).getBoundingClientRect() };
  }
  function saveProgress() {
    if (!d || !restored || detour || (byText && furthest === 0)) return;
    const rounded = Math.round((byText ? placeNow() : furthest) * 1e5) / 1e5;
    // Another device may have read on since this one was looked at, so a book counts from `saved`.
    const [before, done] = byText ? [saved, 1] : [Math.max(saved, d.progress), 0.98];
    if (rounded === before || rounded === d.progress || (!byText && rounded < before)) return;
    if (Math.abs(rounded - before) < stepOf(d) && rounded < done) return;
    saved = rounded;
    const read = d.id;
    void change((m) => m.setProgress(read, rounded));
  }
  onMount(() => {
    const hidden = () => document.visibilityState === 'hidden' && saveProgress();
    document.addEventListener('visibilitychange', hidden);
    return () => {
      document.removeEventListener('visibilitychange', hidden);
      clearTimeout(saveTimer);
      saveProgress();
    };
  });

  // Selection.
  let selTimer: ReturnType<typeof setTimeout> | undefined;
  function readSelection() {
    const s = getSelection();
    if (!s || !bodyEl || s.rangeCount === 0 || s.isCollapsed || (paged && !pagesView)) {
      sel = null;
      return;
    }
    const range = s.getRangeAt(0);
    const span = paged ? pagesView!.spanOf(range) : spanOfRange(bodyEl, range);
    sel = span ? { span, rect: range.getBoundingClientRect() } : null;
  }
  function onSelectionChange() {
    clearTimeout(selTimer);
    selTimer = setTimeout(readSelection, 140);
  }
  function onPointerUp() {
    requestAnimationFrame(() => setTimeout(readSelection, 0));
  }

  async function createFrom({ span, rect: at }: { span: Span; rect: DOMRect }, color: HighlightColor, withNote = false) {
    const r = row;
    if (!r) return;
    const { quote, anchor } = anchorFor(text, span, r.content_id);
    let hid = '';
    if (!(await changeAndSay(async (m) => (hid = await m.createHighlight({ documentId: id, quote, anchor, color }))))) return;
    rememberInk(color);
    getSelection()?.removeAllRanges();
    sel = null;
    if (withNote) editing = { id: hid, rect: at, focusNote: true };
  }

  const marksOf = (hid: string) => Array.from(surface()?.querySelectorAll<HTMLElement>(`mark[data-hid="${CSS.escape(hid)}"]`) ?? []);
  const markOf = (hid: string): HTMLElement | null => marksOf(hid)[0] ?? null;
  async function markReady(hid: string): Promise<HTMLElement | null> {
    const at = placements.find((p) => p.id === hid)?.start;
    if (paged && at !== undefined) await pagesView?.ready(at);
    return markOf(hid);
  }

  /** Beside what was pressed, or else beside the first words of the highlight, once they are in sight. */
  async function openEditor(hid: string, pressed?: Element) {
    const near = pressed ?? (await markReady(hid));
    let rect = near?.getBoundingClientRect() ?? null;
    if (rect && (rect.bottom < 60 || rect.top > innerHeight - 60)) {
      near!.scrollIntoView({ block: 'center', behavior: 'instant' });
      rect = near!.getBoundingClientRect();
    }
    editing = { id: hid, rect, focusNote: false };
  }

  /** Marks are painted anew when a highlight changes, so the browser cannot give the focus back to one. */
  function closeEditor() {
    const hid = editing?.id;
    editing = null;
    if (hid) setTimeout(() => document.activeElement === document.body && markOf(hid)?.focus({ preventScroll: true }), 80);
  }

  function flash(hid: string) {
    for (const m of marksOf(hid)) {
      m.dataset.flash = '';
      setTimeout(() => delete m.dataset.flash, 1300);
    }
  }
  async function jump(hid: string, behavior: ScrollBehavior = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth') {
    const m = await markReady(hid);
    m?.scrollIntoView({ block: 'center', behavior });
    flash(hid);
  }

  /** A person followed a link to a note at the end, and may want to go back to where it was. */
  let detour = $state.raw<{ link: HTMLElement; top: number; landed: number } | null>(null);
  function comeBack() {
    if (!detour) return;
    const { link, top } = detour;
    scrollBy({ top: link.getBoundingClientRect().top - top, behavior: 'instant' });
    detour = null;
    link.focus({ preventScroll: true });
  }

  /** Below the bar at the top. */
  const TOP = 72;
  let contents = $state.raw<{ from: DOMRect | null; here: number } | null>(null);
  const openContents = (from: DOMRect | null) => {
    if (headings.length) contents = { from, here: headingAt(headings, hereInText() ?? 0) };
  };
  function goTo(h: Heading) {
    detour = null;
    showInText(h.start, TOP);
  }

  function onBodyClick(e: MouseEvent) {
    const t = e.target as Element;
    const link = t.closest('a[href]');
    if (link?.getAttribute('href')?.startsWith('#')) {
      e.preventDefault();
      const target = bodyEl?.querySelector(`[id="${CSS.escape(link.getAttribute('href')!.slice(1))}"]`);
      if (!target) return;
      if (detour && target.contains(detour.link)) return comeBack();
      saveProgress();
      const from = detour ?? { link: link as HTMLElement, top: link.getBoundingClientRect().top };
      scrollBy({ top: target.getBoundingClientRect().top - TOP, behavior: 'instant' });
      detour = { ...from, landed: scrollY };
      return;
    }
    if (link) return;
    const mark = t.closest<HTMLElement>('mark[data-hid]');
    if (mark && getSelection()?.isCollapsed !== false) openEditor(mark.dataset.hid!, mark);
  }
  function onBodyKey(e: KeyboardEvent) {
    const mark = (e.target as Element).closest?.<HTMLElement>('mark[data-hid]');
    if (mark && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      openEditor(mark.dataset.hid!, mark);
    }
  }
  function onBodyOver(e: PointerEvent) {
    if (e.pointerType !== 'mouse' || !bodyEl) return;
    const block = blockOf(bodyEl, e.target as Node);
    if (block !== focusedBlock) setBlock(block, 'mouse');
  }

  function setBlock(el: Element | null, by: 'mouse' | 'key') {
    focusedBlock?.removeAttribute('data-focused-block');
    focusedBlock = el;
    el?.setAttribute('data-focused-block', by);
  }

  /** To the paragraph below or above. One that is higher than the screen is read to its end first. */
  function stepBlock(delta: 1 | -1) {
    const box = focusedBlock?.getBoundingClientRect();
    const page = innerHeight * 0.6;
    if (box && box.height > page && (delta > 0 ? box.bottom > innerHeight : box.top < 0)) return scrollBy(0, delta * page);
    const next = paged ? undefined : blocks[focusedBlock ? blocks.indexOf(focusedBlock) + delta : 0];
    if (!next) return scrollBy(0, delta * page);
    setBlock(next, 'key');
    (next as HTMLElement).tabIndex = -1;
    (next as HTMLElement).focus({ preventScroll: true });
    next.scrollIntoView({ block: next.getBoundingClientRect().height > page ? 'start' : 'center', behavior: 'auto' });
  }

  async function highlightHere(withNote: boolean) {
    const color = lastInk();
    if (sel) return createFrom(sel, color, withNote);
    if (!focusedBlock || !bodyEl || !row) {
      toast(paged ? 'Select some text on the page first.' : 'Select some text first, or press ↓ to pick a paragraph.');
      return;
    }
    const span = blockSpan(bodyEl, focusedBlock);
    if (!span) return;
    const same = hls.value.find((h) => {
      const s = resolveSpan(text, h, row.content_id);
      return s && s.start === span.start && s.end === span.end;
    });
    if (same && !withNote) {
      await changeAndSay((m) => m.deleteHighlight(same.id), 'Highlight removed.');
      return;
    }
    if (same) return openEditor(same.id);
    await createFrom({ span, rect: focusedBlock.getBoundingClientRect() }, color, withNote);
  }

  /**
   * One way out per article. A second key press must not act on the screen that comes after. A
   * browser may refuse to go when it was asked too often, so after a while the person can try again.
   */
  let left = false;
  let retry: ReturnType<typeof setTimeout> | undefined;
  onMount(() => () => {
    clearTimeout(retry);
    left = true;
  });
  function away(go: () => void) {
    if (left) return;
    left = true;
    retry = setTimeout(() => (left = false), 1000);
    go();
  }
  const toList = () => (canGoBack() ? history.back() : go(from ?? `#/${origin ?? 'inbox'}`));
  const leave = () => away(toList);

  /** Asked anew, because a key can be faster than what is on screen. */
  const fresh = async (): Promise<Neighbours> => (queue ? neighbours(app.replica!.db, queue, id) : {});
  /** Stays one step from the list, however many articles were read on the way. */
  const toArticle = (to: Document) => go(hrefFor({ name: 'read', id: to.id }), { replace: true });

  async function step(delta: 1 | -1) {
    if (!queue || left) return;
    const { next, previous } = await fresh();
    const to = delta > 0 ? next : previous;
    if (to) away(() => toArticle(to));
    else if (!left) toast(delta > 0 ? 'This is the last article in the list.' : 'This is the first article in the list.');
  }

  /** Two lines stay on screen, to go on from. */
  function page() {
    if (scrollY + innerHeight >= document.documentElement.scrollHeight - 2) return void step(1);
    scrollBy({ top: innerHeight - 130, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
  }

  const hasList = $derived(!!from && layout.split);
  function toggleList() {
    if (!hasList) return;
    setReading({ beside: !prefs.current.beside });
    void tick().then(() => document.activeElement === document.body && titleEl?.focus({ preventScroll: true }));
  }

  let moving = false;
  async function relocate(to: Location) {
    const cur = d;
    if (!cur || cur.location === to || moving || left) return;
    moving = true;
    const { next, previous } = await fresh();
    const moved = await moveArticle(cur, to);
    moving = false;
    if (!moved) return;
    if (queue?.focused === id) queue.focused = (next ?? previous)?.id ?? null;
    away(() => (next && (beside || prefs.current.after === 'next') ? toArticle(next) : toList()));
  }

  onMount(() =>
    offer('reader', {
      back: leave,
      article: (delta) => void step(delta),
      move_to: relocate,
      toggleSeen: () => d && void markArticles([d], !d.seen, queue),
      highlight: () => void highlightHere(false),
      note: () => void highlightHere(true),
      block: stepBlock,
      page,
      list: toggleList,
      contents: () => openContents(null),
      pages: () => void togglePages(),
      size: (by) => stepReading('size', by),
      width: (by) => stepReading('width', by),
    }),
  );

  const editingHighlight = $derived(editing ? hls.value.find((h) => h.id === editing!.id) : undefined);
  const unplacedHighlights = $derived(hls.value.filter((h) => unplaced.has(h.id)));
  const site = $derived(d ? siteOf(d) : '');
  const places: { to: Location; label: string; icon: 'inbox' | 'later' | 'archive'; key: string }[] = [
    { to: 'inbox', label: 'Inbox', icon: 'inbox', key: 'I' },
    { to: 'later', label: 'Later', icon: 'later', key: 'L' },
    { to: 'archive', label: 'Archive', icon: 'archive', key: 'E' },
  ];
  $effect(() => {
    document.documentElement.toggleAttribute('data-dock', !!d && below);
    return () => document.documentElement.removeAttribute('data-dock');
  });
  let progressNow = $state(0);
  /** The title went off the top. */
  let past = $state(false);
  /** On a touch screen the bars leave while a person reads on, and come back when they look back. */
  let tucked = $state(false);
  $effect(() => {
    let turn = scrollY;
    let last = scrollY;
    const on = () => {
      const max = document.documentElement.scrollHeight - innerHeight;
      progressNow = max > 0 ? Math.min(1, scrollY / max) : 0;
      past = !!titleEl && titleEl.getBoundingClientRect().bottom < 48;
      if ((scrollY - last) * (last - turn) < 0) turn = last;
      last = scrollY;
      if (scrollY < 80 || scrollY > max - 80 || turn - scrollY > 24) tucked = false;
      else if (scrollY - turn > 40) tucked = true;
    };
    addEventListener('scroll', on, { passive: true });
    on();
    return () => removeEventListener('scroll', on);
  });
</script>

<svelte:window onscroll={onScroll} />
<svelte:document onselectionchange={onSelectionChange} onpointerup={onPointerUp} />

<div class={['reader', paged && 'paged', below && tucked && !sel && !detour && 'quiet']} bind:this={root}>
  <p id="mark-hint" hidden>Highlight. Press Enter to edit.</p>
  <div class="meter" aria-hidden="true"><i style:width="{Math.round(progressNow * 100)}%"></i></div>
  <header class="top">
    <button type="button" class="btn quiet tool" onclick={leave} aria-label={beside ? 'Close the article' : 'Back to the list'} title={`${beside ? 'Close the article' : 'Back to the list'} (U)`}><Icon name={beside ? 'close' : 'back'} /></button>
    {#if d}
      {#if hasList}
        <button type="button" class="btn quiet tool" aria-label="List beside the article" aria-pressed={beside} title={`${beside ? 'Hide' : 'Show'} the list ([)`} onclick={toggleList}><Icon name="list" /></button>
      {/if}
      {#if !below && near}
        <button type="button" class="btn quiet tool" aria-label="Previous article" title="Previous article (K)" disabled={!near.previous} onclick={() => step(-1)}><Icon name="up" /></button>
        <button type="button" class="btn quiet tool" aria-label="Next article" title="Next article (J)" disabled={!near.next} onclick={() => step(1)}><Icon name="down" /></button>
      {/if}
      <p class={['running', past && 'past']} aria-hidden="true">{d.title}</p>
      {#if !below}
        <div class="places" role="group" aria-label="Where this article lives">
          {#each places as p (p.to)}
            <button type="button" class="place" aria-label={p.label} aria-pressed={d.location === p.to} onclick={() => relocate(p.to)} title={`${p.label} (${p.key})`}>
              <Icon name={p.icon} size={20} /><span>{p.label}</span>
            </button>
          {/each}
        </div>
        {#if !margins && hls.value.length}
          <button type="button" class="btn quiet tool" aria-label={plural(hls.value.length, 'highlight')} aria-haspopup="dialog" title="Highlights" onclick={(e) => (sheet = e.currentTarget.getBoundingClientRect())}><Icon name="highlights" /><span class="count num">{hls.value.length}</span></button>
        {/if}
      {/if}
      {#if headings.length}
        <button type="button" class="btn quiet tool" aria-label="Contents" aria-haspopup="dialog" title="Contents (C)" onclick={(e) => openContents(e.currentTarget.getBoundingClientRect())}><Icon name="contents" /></button>
      {/if}
      {#if d.kind === 'pdf' && !scan}
        <button type="button" class="btn quiet tool" aria-label="Original pages" aria-pressed={asPages} title={`${asPages ? 'Show the text' : 'Show the original pages'} (O)`} onclick={togglePages}><Icon name="pages" /></button>
      {/if}
      <button type="button" class="btn quiet tool" aria-label="Appearance" aria-haspopup="dialog" title="Text size, line length and theme" onclick={(e) => (appearance = e.currentTarget.getBoundingClientRect())}><Icon name="text" /></button>
      {#if d.url}
        <a class="btn quiet tool" aria-label="Open original" title="Open original" href={d.url} target="_blank" rel="noopener noreferrer"><Icon name="open" size={20} /></a>
      {/if}
    {/if}
  </header>

  {#if !doc.ready}
    <p class="state" role="status">Opening.</p>
  {:else if !d}
    <div class="state">
      <h1>This article is not in your library</h1>
      <p class="hint">It may have been deleted, or it belongs to someone else.</p>
      <p><a class="btn" href="#/inbox">Go to the inbox</a></p>
    </div>
  {:else}
    <div class="page"><div class="grid">
      <article class="column" bind:this={columnEl}>
        <header class="title">
          <h1 bind:this={titleEl} tabindex="-1">{d.title}</h1>
          <div class="byline">
            {#if d.author}<span>{d.author}</span>{/if}
            {#if feed.value}<a href={hrefFor({ name: 'feed', sub: feed.value.id })}>{nameOf(feed.value)}</a>{:else if site}<span>{site}</span>{/if}
            {#if d.published_at}<span title={fullDate(d.published_at)}>{ago(d.published_at)}</span>{/if}
            {#if d.word_count}<span>{readingTime(d.word_count)}</span>{/if}
            {#if d.content_state !== 'none' && d.kind !== 'article'}<a href={`/api/v1/documents/${d.id}/file`} download>Download the {d.kind === 'pdf' ? 'PDF' : 'EPUB'}</a>{/if}
            <TagEditor quiet bind:asked={tagging} tags={d.tags} suggestions={docTags.value} label="Article tags" onchange={(tags) => change((m) => m.setDocumentTags(d.id, tags))} />
          </div>
        </header>

        {#if notice}
          <div class="block" role="status" data-testid="body-notice">
            <p>{notice.text}</p>
            {#if notice.hint}<p class="hint">{notice.hint}</p>{/if}
            {#if notice.failed}
              <p class="again">
                <button type="button" class="btn small" disabled={retrying} onclick={tryAgain}>Try again</button>
                {#if d.url}<a class="btn quiet small" href={d.url} target="_blank" rel="noopener noreferrer">Open original</a>{/if}
              </p>
            {/if}
          </div>
        {/if}

        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="prose body" hidden={paged} bind:this={bodyEl} onclick={onBodyClick} onkeydown={onBodyKey} onpointerover={onBodyOver}></div>
        {#if paged && pages && pages.of === row?.content_id}
          {#key pages}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div bind:this={pagesEl} onclick={onBodyClick} onkeydown={onBodyKey}>
              <Pages bind:this={pagesView} pages={pages.list} {text} {placements} onresize={measure} />
            </div>
          {/key}
        {/if}
        <footer class="end">
          {#if d.location !== 'archive'}<button type="button" class="btn" onclick={() => relocate('archive')}><Icon name="archive" size={20} />Archive</button>{/if}
          {#if near?.next}<button type="button" class="btn next" onclick={() => step(1)}><span class="hint">Next</span><span class="t">{near.next.title}</span></button>{/if}
        </footer>
      </article>

      <div class="margin" bind:this={marginEl} hidden={!margins}>
        {#if margins}
          <MarginNotes
            placed={placedTops}
            unplaced={unplacedHighlights}
            height={articleHeight}
            onopen={(h, el) => openEditor(h.id, el)}
          />
        {/if}
      </div>
    </div></div>
  {/if}

  <div class="dock">
    {#if sel && !editing}
      <SelectionBar rect={sel.rect} last={lastInk()} onpick={(c) => createFrom(sel!, c)} onnote={() => createFrom(sel!, lastInk(), true)} ondismiss={() => (getSelection()?.removeAllRanges(), (sel = null))} />
    {/if}
    {#if detour}<button type="button" class="btn back" onclick={comeBack}><Icon name="up" size={20} />Back to where you were</button>{/if}
    {#if d && below}
      <ReaderBar location={d.location} {near} highlights={hls.value.length} onmove={relocate} onstep={step} onsheet={(from) => (sheet = from)} />
    {/if}
  </div>
  {#if sheet}<MarginSheet highlights={hls.value} {unplaced} from={sheet} onjump={(h) => jump(h.id)} onedit={(h) => openEditor(h.id)} onclose={() => (sheet = null)} />{/if}
  {#if contents}<Contents {headings} here={contents.here} from={contents.from} onpick={goTo} onclose={() => (contents = null)} />{/if}
  {#if appearance}<Appearance from={appearance} onclose={() => (appearance = null)} />{/if}
  {#if editingHighlight}
    {#key editingHighlight.id}<HighlightEditor
      highlight={editingHighlight}
      anchor={editing!.rect}
      suggestions={hlTags.value}
      focusNote={editing!.focusNote}
      onclose={closeEditor}
    />{/key}
  {/if}
</div>

<style>
  .reader { min-height: 100dvh; min-width: 0; display: flex; flex-direction: column; }
  .meter { position: sticky; top: 0; z-index: 12; height: 3px; margin-bottom: -3px; pointer-events: none; }
  .meter i { display: block; height: 100%; background: var(--enamel); transition: width 0.15s linear; }
  .top { position: sticky; top: 0; z-index: 10; display: flex; align-items: center; gap: 0.1rem; padding: calc(0.3rem + var(--safe-t)) calc(0.4rem + var(--safe-r)) 0.3rem calc(0.4rem + var(--edge-l)); background: var(--ground); border-bottom: 1px solid var(--rule); transition: transform 0.2s ease-out; }
  .tool { position: relative; flex: none; padding: 0; width: 2.75rem; }
  .tool[aria-pressed='true'] { color: var(--enamel); }
  .count { position: absolute; top: 0.25rem; right: 0.15rem; font-size: 0.68rem; line-height: 1.05rem; min-width: 1.05rem; padding: 0 0.25rem; text-align: center; background: var(--enamel-soft); border-radius: 1rem; }
  .running { flex: 1; min-width: 0; padding: 0 0.6rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 0.92rem; font-weight: 560; color: var(--steel); opacity: 0; transition: opacity 0.15s; }
  .running.past { opacity: 1; }
  .places { flex: none; display: flex; border: 1px solid var(--rule); border-radius: 0.55rem; overflow: hidden; margin-right: 0.3rem; }
  .place { display: inline-flex; align-items: center; justify-content: center; gap: 0.4rem; min-width: 2.6rem; min-height: 2.4rem; padding: 0 0.6rem; color: var(--steel); font-size: 0.92rem; }
  .place span { display: none; }
  .place + .place { border-left: 1px solid var(--rule); }
  .place[aria-pressed='true'] { background: var(--enamel); color: var(--on-enamel); }
  .place:not([aria-pressed='true']):hover { background: var(--enamel-soft); color: var(--ink); }

  .dock { position: sticky; bottom: 0; z-index: 11; margin-top: auto; transition: transform 0.2s ease-out; }
  /* What is placed on the screen inside a moving box would move with it. */
  .dock:has(> :global(.float)) { transition: none; }
  .quiet .top:not(:has(:focus-visible)) > * { opacity: 0; }
  .quiet .top:not(:has(:focus-visible)) { transform: translateY(calc(-100% + var(--safe-t))); }
  .quiet .dock:not(:has(:focus-visible)) { transform: translateY(100%); }

  .page { container: page / inline-size; padding: 0 var(--safe-r) 0 var(--edge-l); }
  .grid { --side: clamp(1.1rem, 4cqi, 4rem); display: grid; grid-template-columns: 1fr min(100cqi - 2 * var(--side), var(--measure) * var(--read-size)) 1fr; padding: clamp(1.2rem, 3.5cqi, 2.6rem) 0 4rem; }
  .paged .grid { --side: clamp(0.4rem, 3cqi, 3rem); grid-template-columns: 1fr min(100cqi - 2 * var(--side), var(--measure) * var(--read-size) * 1.3) 1fr; }
  .column { grid-column: 2; min-width: 0; }
  .margin { padding: 0 1.2rem 0 1.8rem; }
  .title { display: grid; gap: 0.8rem; margin-bottom: 1.6rem; }
  h1:focus { outline: none; }
  h1 { font-family: var(--font-read); font-size: clamp(1.55rem, 1.1rem + 2.6cqi, 2.9rem); line-height: 1.14; letter-spacing: -0.014em; font-weight: 700; text-wrap: balance; font-variation-settings: 'opsz' 36; }
  .byline { display: flex; flex-wrap: wrap; align-items: center; gap: 0.1rem 1.1rem; font-size: 0.92rem; color: var(--steel); }
  .block { margin-bottom: 1.2rem; padding: 0.7rem 0.9rem; border-left: 3px solid var(--rule); display: grid; gap: 0.5rem; color: var(--steel); }
  .again { display: flex; flex-wrap: wrap; gap: 0.4rem; color: var(--ink); }
  .again a { text-decoration: none; }
  .state { padding: 3rem 1.2rem; max-width: 30rem; margin-inline: auto; display: grid; gap: 0.8rem; color: var(--steel); }
  .end { margin-top: 3rem; display: grid; gap: 0.6rem; justify-items: center; }
  .next { display: grid; justify-items: start; justify-content: start; gap: 0.1rem; width: 100%; padding: 0.8rem 1.1rem; text-align: left; }
  .next .t { font-weight: 650; line-height: 1.3; }
  .margin[hidden], .body[hidden] { display: none; }
  .back { display: flex; margin: 0 auto 0.7rem; background: var(--raise); box-shadow: 0 6px 20px rgb(0 0 0 / 0.18); }
  .body :global([data-focused-block]:focus) { outline: none; }

  @media (min-width: 1500px) { .place span { display: inline; } }
</style>
