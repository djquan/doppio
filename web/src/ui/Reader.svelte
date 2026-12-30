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
  import { byPlace, fromKindle } from '../lib/highlight.ts';
  import { ago, fullDate, plural, readingTime, siteOf } from '../lib/format.ts';
  import type { ContentRow, Db } from '../replica/db.ts';
  import { allDocumentTags, findDocument, highlightsOf } from '../replica/queries.ts';
  import { settle } from '../api/client.ts';
  import { ensureContent, ensurePages } from '../sync/content.ts';
  import { noticeFor, type Download } from '../reader/notice.ts';
  import { anchorFor, type Placement, type Span } from '../reader/anchor.ts';
  import { resolveIn } from '../reader/quotes.ts';
  import { headingAt, type Heading } from '../reader/contents.ts';
  import { keepPlace, type Surface } from '../reader/place.svelte.ts';
  import { change, changeAndSay } from './change.ts';
  import { neighbours, type Neighbours, type Queue } from './queue.svelte.ts';
  import { askToDelete, deleteArticle, deleteHighlight, markArticles, moveArticle } from './triage.ts';
  import BookHighlights from './BookHighlights.svelte';
  import Appearance from './Appearance.svelte';
  import Contents from './Contents.svelte';
  import Related from './Related.svelte';
  import RecoveredHighlights from './RecoveredHighlights.svelte';
  import ExportHighlights from './ExportHighlights.svelte';
  import FindInArticle from './FindInArticle.svelte';
  import HighlightEditor from './HighlightEditor.svelte';
  import Icon from './Icon.svelte';
  import MarginNotes from './MarginNotes.svelte';
  import MarginSheet from './MarginSheet.svelte';
  import Popup from './Popup.svelte';
  import Pages from './Pages.svelte';
  import ReaderBar from './ReaderBar.svelte';
  import SelectionBar from './SelectionBar.svelte';
  import TagEditor from './TagEditor.svelte';
  import TextBody from './TextBody.svelte';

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
  const savedId = $derived(doc.value?.id);
  const subscriptionId = $derived(doc.value?.subscription_id);
  const pinned = live(() => savedId, async (r, i) => i ? r.db.get('pins', i) : undefined, undefined);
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
  const feed = live(() => subscriptionId, async (r, s) => (s ? r.db.get('subscriptions', s) : undefined), undefined as Subscription | undefined);
  let tagging = $state(false);
  const docTags = live(() => tagging, async (r, on) => (on ? allDocumentTags(r.db) : []), [] as string[]);

  // svelte-ignore state_referenced_locally
  queue?.open(id);
  const around = live(() => id, async (r, i) => (queue ? neighbours(r.db, queue, i) : null), null as Neighbours | null);
  const near = $derived(queue ? (around.value ?? {}) : null);
  /** A book from Kindle has highlights and no text. It is not a part of the lists. */
  const book = $derived(fromKindle(doc.value));
  let sheet = $state.raw<DOMRect | null>(null);
  let appearance = $state.raw<DOMRect | null>(null);
  let menu = $state.raw<DOMRect | null>(null);
  let related = $state.raw<DOMRect | null>(null);
  let recover = $state.raw<DOMRect | null>(null);
  let exporting = $state.raw<{ from: DOMRect; id: string } | null>(null);
  const copies = live(() => !!menu && !book, (r, show) => show ? r.db.count('recovered') : Promise.resolve(0), 0);
  const prefs = fromStore(reading);

  let root = $state<HTMLElement>();
  let bodyEl = $state<HTMLElement>();
  let wordsEl = $state<HTMLElement>();
  let titleEl = $state<HTMLElement>();
  let marginEl = $state<HTMLElement>();
  let columnEl = $state<HTMLElement>();
  /** The space beside the text can hold the highlights. The text itself never makes room for them. */
  let margins = $state(false);
  let narrow = $state(false);
  /** The article has its buttons at the bottom, where a thumb is. */
  const below = $derived(!book && (layout.touch || narrow));
  let download = $state<Download>('loading');
  let offline = $state(false);
  let retrying = $state(false);
  let coverless = $state(false);
  let placedTops = $state<{ highlight: Highlight; top: number }[]>([]);
  let articleHeight = $state(0);
  let sel = $state<{ span: Span; rect: DOMRect } | null>(null);
  let editing = $state<{ id: string; rect: DOMRect | null; focusNote: boolean } | null>(null);
  let origin: Location | null = null;

  const d = $derived(doc.value);
  let unstored = $state.raw<ContentRow>();
  const row = $derived(content.value && content.value.content_id === d?.content_id ? content.value : unstored ?? content.value);

  // A PDF can be read as text, or as the pages that were printed. Both have the same words, so a
  // highlight, a chapter and the place a person is at mean the same in either.
  // svelte-ignore state_referenced_locally
  let asPages = $state(readsAsPages(id));
  let pages = $state.raw<{ of: number; list: FilePage[]; temporary: boolean } | null>(null);
  let pagesView = $state<Pages>();
  let textView = $state<TextBody>();
  let noPages = $state<'offline' | 'missing' | null>(null);
  /** Pictures of pages and no words on them. */
  const scan = $derived(d?.kind === 'pdf' && d.content_state === 'ready' && row !== undefined && !row.html.trim());
  const paged = $derived(d?.kind === 'pdf' && (asPages || scan));
  const notice = $derived(d && !(book && hls.value.length) ? noticeFor(d, row?.html, download, offline, paged ? (noPages ?? 'shown') : null) : null);
  const notSaved = $derived(row && (row === unstored || (paged && pages?.of === row.content_id && pages.temporary)));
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
      if (!r.open || here() || key !== pagesAsked) return;
      noPages = typeof got === 'string' ? got : null;
      if (typeof got !== 'string') {
        const temporary = 'temporary' in got;
        pages = { of: body.content_id, list: temporary ? got.temporary : got, temporary };
      }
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
    unstored = undefined;
    void ensureContent(r, e.api, cur, { fetchImage: patientFetch }).then((got) => {
      if (!r.open || asked !== key) return;
      if (typeof got === 'string') download = got;
      else if ('temporary' in got) unstored = got.temporary;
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

  // Focus lays out the article. Let the cached text and its marks settle together first.
  $effect(() => {
    const title = titleEl;
    if (!title || !content.ready || !hls.ready) return;
    void tick().then(() => {
      const active = document.activeElement;
      if (active === document.body || active?.closest('[data-pane]')) title.focus({ preventScroll: true });
    });
  });

  let rendered = $state.raw<{ text: string; headings: Heading[] } | null>(null);
  const text = $derived(rendered?.text ?? '');
  let finding = $state(false);
  let more = $state<HTMLButtonElement>();
  const searchable = $derived(!book && !paged && text && CSS.highlights && bodyEl);
  function find() {
    if (searchable) finding = true;
  }
  async function closeFind() {
    finding = false;
    await tick();
    more?.focus({ preventScroll: true });
  }
  const headings = $derived(rendered?.headings ?? []);
  /** Where the words of the article are now. */
  const surface = $derived<Surface | undefined>(rendered ? (paged ? pagesView : textView) : undefined);
  const locations = $derived.by(() => {
    const found: Placement[] = [];
    const lost = new Set<string>();
    if (row && rendered) {
      const resolve = resolveIn(text, row.content_id);
      for (const h of hls.value) {
        const span = resolve(h);
        if (span) found.push({ id: h.id, ...span, color: h.color });
        else lost.add(h.id);
      }
    }
    return { found, lost };
  });
  const placements = $derived(locations.found);
  $effect(() => {
    if (placements.length) void tick().then(measure);
    else placedTops = [];
  });

  function measure() {
    if (!wordsEl || !marginEl || marginEl.hidden) return;
    const base = marginEl.getBoundingClientRect().top;
    articleHeight = wordsEl.getBoundingClientRect().bottom - base;
    const tops = surface?.tops();
    placedTops = hls.value.flatMap((h) => {
      const top = tops?.get(h.id);
      return top == null ? [] : [{ highlight: h, top: Math.max(0, top - base) }];
    });
  }

  const place = keepPlace({
    surface: () => surface,
    doc: () => d,
    contentId: () => row?.content_id,
    length: () => text.length,
    scanPages: () => scan ? pages?.list.length ?? 0 : 0,
    // A font or image arriving late can move the words without changing the column width or text size.
    layout: () => (columnEl && bodyEl ? `${innerHeight} ${columnEl.clientWidth} ${bodyEl.clientHeight} ${getComputedStyle(bodyEl).fontSize}` : ''),
    toHighlight: async () => {
      if (!focusHighlight || !placements.some((p) => p.id === focusHighlight)) return false;
      await jump(focusHighlight, 'instant');
      return true;
    },
    save: (progress, position) => {
      const read = d!.id;
      return changeAndSay((m) => m.setProgress(read, progress, position));
    },
  });
  $effect(() => {
    const [reader, column, body] = [root, columnEl, bodyEl];
    if (!reader || !column) return;
    const ro = new ResizeObserver(() => {
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
      narrow = reader.clientWidth < Math.max(520, 32.5 * rem);
      margins = (reader.clientWidth - column.clientWidth) / 2 >= 224;
      if (body) place.resized();
      updateBars();
      // A newly visible margin has no position until Svelte removes its hidden attribute.
      if (margins) void tick().then(measure);
    });
    ro.observe(reader);
    ro.observe(column);
    if (body) ro.observe(body);
    return () => ro.disconnect();
  });

  function togglePages() {
    if (d?.kind !== 'pdf' || scan) return;
    finding = false;
    place.leave();
    textView?.pick(null);
    rememberAsPages(id, !asPages);
    asPages = !asPages;
  }

  // Beside the highlights, the next one a person picks can be in the same article.
  let sought = untrack(() => focusHighlight);
  $effect(() => {
    if (!focusHighlight || focusHighlight === sought) return;
    sought = focusHighlight;
    untrack(() => void jump(focusHighlight!));
  });

  // Selection.
  let selTimer: ReturnType<typeof setTimeout> | undefined;
  function readSelection() {
    const s = getSelection();
    if (!s || !surface || s.rangeCount === 0 || s.isCollapsed) {
      sel = null;
      return;
    }
    const range = s.getRangeAt(0);
    const span = surface.spanOf(range);
    sel = span ? { span, rect: range.getBoundingClientRect() } : null;
  }
  function onScroll() {
    updateBars();
    place.scrolled();
    const picked = getSelection();
    if (sel && picked?.rangeCount) sel = { ...sel, rect: picked.getRangeAt(0).getBoundingClientRect() };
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

  const marksOf = (hid: string) => Array.from(wordsEl?.querySelectorAll<HTMLElement>(`mark[data-hid="${CSS.escape(hid)}"]`) ?? []);
  const markOf = (hid: string): HTMLElement | null => marksOf(hid)[0] ?? null;
  async function markReady(hid: string): Promise<HTMLElement | null> {
    const at = placements.find((p) => p.id === hid)?.start;
    if (at !== undefined) await surface?.ready(at);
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

  async function closeSheet() {
    sheet = null;
    await tick();
    // Resizing can move the opener between toolbars or replace it with the margin.
    if (document.activeElement === document.body) {
      (root?.querySelector<HTMLButtonElement>('[data-open-highlights]') ?? titleEl)?.focus({ preventScroll: true });
    }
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

  let contents = $state.raw<{ from: DOMRect | null; here: number } | null>(null);
  const openContents = (from: DOMRect | null) => {
    if (headings.length) contents = { from, here: headingAt(headings, place.here() ?? 0) };
  };

  function onBodyClick(e: MouseEvent) {
    const t = e.target as Element;
    const link = t.closest('a[href]');
    if (link?.getAttribute('href')?.startsWith('#')) {
      e.preventDefault();
      const target = wordsEl?.querySelector(`[id="${CSS.escape(link.getAttribute('href')!.slice(1))}"]`);
      if (target) place.follow(link as HTMLElement, target);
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

  async function highlightHere(withNote: boolean) {
    if (book) return;
    const color = lastInk();
    if (sel) return createFrom(sel, color, withNote);
    const picked = textView?.pickedPart();
    if (!picked || !row) {
      toast(paged ? 'Select some text on the page first.' : 'Select some text first, or press ↓ to pick a paragraph.');
      return;
    }
    const resolve = resolveIn(text, row.content_id);
    const same = hls.value.find((h) => {
      const s = resolve(h);
      return s && s.start === picked.span.start && s.end === picked.span.end;
    });
    if (same && !withNote) {
      const problem = await deleteHighlight(same.id, 'Highlight removed.');
      if (problem) toast(problem);
      return;
    }
    if (same) return openEditor(same.id);
    await createFrom(picked, color, withNote);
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
  /** Do something that takes the article out of the list, and go on to the next one or back. */
  async function finish(act: () => Promise<boolean>) {
    if (moving || left) return;
    moving = true;
    const { next, previous } = await fresh();
    const done = await act();
    moving = false;
    if (!done) return;
    if (queue?.focused === id) queue.focused = (next ?? previous)?.id ?? null;
    away(() => (next && (beside || prefs.current.after === 'next') ? toArticle(next) : toList()));
  }

  const relocate = (to: Location) => {
    const cur = d;
    if (cur && !book && cur.location !== to) void finish(() => moveArticle(cur, to));
  };
  /** The article that goes while it is still on screen, until the reader has left it. */
  let deleting = $state('');
  $effect(() => {
    void id;
    return () => (deleting = '');
  });
  const remove = () => {
    const cur = d;
    if (!cur) return;
    void askToDelete(cur, () => {
      deleting = cur.id;
      void finish(() => deleteArticle(cur));
    });
  };
  const toggleSeen = () => d && !book && void markArticles([d], !d.seen, queue);

  async function togglePin(pages = false) {
    if (!d || !pinned.ready) return;
    const article = d.id;
    const keep = pages ? 'pages' : !pinned.value;
    let message = '';
    const problem = await change(async (m) => {
      const status = await m.pinOffline(article, keep);
      if (status === 'removed') message = 'Offline pin removed.';
      else if (pages) message = 'PDF pinned. Check page downloads in Reading settings.';
      else if (status === 'ready') message = 'Text pinned on this device.';
      else message = 'Pinned. Text will download when available.';
    });
    toast(problem || message);
  }

  /** Close the menu first, so focus is back on the page. */
  function choose(act: () => void) {
    menu = null;
    void tick().then(act);
  }

  async function forExport(db: Db) {
    const article = d;
    if (!article || article.id !== exporting?.id) return [];
    const items = await highlightsOf(db, article.id);
    return [{ doc: article, items: items.sort(byPlace) }];
  }

  onMount(() =>
    offer('reader', {
      back: leave,
      article: (delta) => void step(delta),
      move_to: relocate,
      toggleSeen,
      remove,
      highlight: () => void highlightHere(false),
      note: () => void highlightHere(true),
      block: (delta) => surface?.step(delta),
      page,
      list: toggleList,
      contents: () => openContents(null),
      find,
      pages: togglePages,
      size: (by) => stepReading('size', by),
      width: (by) => stepReading('width', by),
    }),
  );

  const editingHighlight = $derived(editing ? hls.value.find((h) => h.id === editing!.id) : undefined);
  const unplaced = $derived(locations.lost);
  const unplacedHighlights = $derived(hls.value.filter((h) => unplaced.has(h.id)));
  const site = $derived(d && !book ? siteOf(d) : '');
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
  let turn = 0;
  let last: number | undefined;
  function onResize() {
    // A height-only resize can leave every observed element the same size.
    place.resized();
    updateBars();
  }

  // ResizeObserver gives us the first layout without measuring the loading screen.
  function updateBars() {
    if (!titleEl) return;
    const y = scrollY;
    const max = document.documentElement.scrollHeight - innerHeight;
    progressNow = max > 0 ? Math.min(1, y / max) : 0;
    past = titleEl.getBoundingClientRect().bottom < 48;
    if (last === undefined || (y - last) * (last - turn) < 0) turn = last ?? y;
    last = y;
    if (y < 80 || y > max - 80 || turn - y > 24) tucked = false;
    else if (y - turn > 40) tucked = true;
  }
</script>

<svelte:window onscroll={onScroll} onresize={onResize} />
<svelte:document onselectionchange={onSelectionChange} onpointerup={onPointerUp} />

<div class={['reader', paged && 'paged', below && tucked && !finding && !sel && !place.detour && !place.updated && 'quiet']} bind:this={root}>
  <p id="mark-hint" hidden>Highlight. Press Enter to edit.</p>
  <div class="meter" aria-hidden="true"><i style:width="{Math.round(progressNow * 100)}%"></i></div>
  <header class="top">
    {#if finding && searchable}
      <FindInArticle body={searchable} reveal={place.preview} close={closeFind} />
    {:else}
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
        {#if !below && !book}
          <div class="places" role="group" aria-label="Where this article lives">
            {#each places as p (p.to)}
              <button type="button" class="place" aria-label={p.label} aria-pressed={d.location === p.to} onclick={() => relocate(p.to)} title={`${p.label} (${p.key})`}>
                <Icon name={p.icon} size={20} /><span>{p.label}</span>
              </button>
            {/each}
          </div>
          {#if !margins && hls.value.length}
            <button type="button" class="btn quiet tool" data-open-highlights aria-label={plural(hls.value.length, 'highlight')} aria-haspopup="dialog" title="Highlights" onclick={(e) => (sheet = e.currentTarget.getBoundingClientRect())}><Icon name="highlights" /><span class="count num">{hls.value.length}</span></button>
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
        <button bind:this={more} type="button" class="btn quiet tool" aria-label="More actions" aria-haspopup="dialog" title="More actions" onclick={(e) => (menu = e.currentTarget.getBoundingClientRect())}><Icon name="more" /></button>
      {/if}
    {/if}
  </header>

  {#if !doc.ready || !content.ready || !hls.ready}
    <p class="state" role="status">Opening.</p>
  {:else if !d}
    {#if deleting !== id}
      <div class="state">
        <h1>This article is not in your library</h1>
        <p class="hint">It may have been deleted, or it belongs to someone else.</p>
        <p><a class="btn" href="#/inbox">Go to the inbox</a></p>
      </div>
    {/if}
  {:else}
    <div class="page"><div class="grid">
      <article class="column" bind:this={columnEl}>
        <header class={['title', book && 'bound']}>
          {#if book && d.image_url && !coverless}<img class="cover" src={d.image_url} alt="" onerror={() => (coverless = true)} />{/if}
          <h1 bind:this={titleEl} tabindex="-1">{d.title}</h1>
          <div class="byline">
            {#if d.author}<span>{d.author}</span>{/if}
            {#if book}<span>{plural(hls.value.length, 'highlight')} from Kindle</span>{/if}
            {#if feed.value}<a href={hrefFor({ name: 'feed', sub: feed.value.id })}>{nameOf(feed.value)}</a>{:else if site}<span>{site}</span>{/if}
            {#if d.published_at}<span title={fullDate(d.published_at)}>{ago(d.published_at)}</span>{/if}
            {#if d.word_count}<span>{readingTime(d.word_count)}</span>{/if}
            {#if d.content_state !== 'none' && d.kind !== 'article'}<a href={`/api/v1/documents/${d.id}/file`} download>Download the {d.kind === 'pdf' ? 'PDF' : 'EPUB'}</a>{/if}
            <TagEditor quiet bind:asked={tagging} tags={d.tags} suggestions={docTags.value} label={book ? 'Book tags' : 'Article tags'} onchange={(tags) => change((m) => m.setDocumentTags(d.id, { before: d.tags, tags }))} />
          </div>
        </header>

        {#if notice || notSaved}
          <div class="block" role="status" data-testid="body-notice">
            {#if notice}<p>{notice.text}</p>{/if}
            {#if notice?.hint}<p class="hint">{notice.hint}</p>{/if}
            {#if notSaved}<p>Doppio is out of storage. This copy is not saved for offline reading.</p>{/if}
            {#if notice?.failed}
              <p class="again">
                <button type="button" class="btn small" disabled={retrying} onclick={tryAgain}>Try again</button>
                {#if d.url}<a class="btn quiet small" href={d.url} target="_blank" rel="noopener noreferrer">Open original</a>{/if}
              </p>
            {/if}
          </div>
        {/if}

        {#if book}
          <BookHighlights highlights={hls.value} sought={focusHighlight} onopen={(h, el) => openEditor(h.id, el)} />
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div bind:this={wordsEl} onclick={onBodyClick} onkeydown={onBodyKey}>
            <TextBody bind:this={textView} bind:el={bodyEl} {row} placements={paged ? [] : placements} hidden={paged} onrender={(got) => (rendered = got)} onlost={() => app.replica?.bus.emit(['pins'])} />
            {#if paged && pages && pages.of === row?.content_id}
              {#key pages}<Pages bind:this={pagesView} pages={pages.list} {text} {placements} onresize={measure} onlost={() => app.replica?.bus.emit(['pins'])} />{/key}
            {/if}
          </div>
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
    {#if place.detour}<button type="button" class="btn back" onclick={place.comeBack}><Icon name="up" size={20} />Back to where you were</button>
    {:else if place.updated && !sel && !finding && !editing}
      <div class="back bookmark" role="status">
        <button type="button" class="btn quiet" onclick={place.resumeUpdate}>Go to updated bookmark</button>
        <button type="button" class="btn quiet tool" aria-label="Dismiss bookmark update" onclick={place.dismissUpdate}><Icon name="close" size={18} /></button>
      </div>
    {/if}
    {#if d && below}
      <ReaderBar location={d.location} {near} highlights={hls.value.length} onmove={relocate} onstep={step} onsheet={(from) => (sheet = from)} />
    {/if}
  </div>
  {#if sheet}<MarginSheet highlights={hls.value} {unplaced} from={sheet} onjump={(h) => jump(h.id)} onedit={(h) => openEditor(h.id)} onclose={closeSheet} />{/if}
  {#if contents}<Contents {headings} here={contents.here} from={contents.from} onpick={(h) => place.goTo(h.start)} onclose={() => (contents = null)} />{/if}
  {#if related && d}<Related source={d} from={related} onclose={() => (related = null)} />{/if}
  {#if exporting && d && exporting.id === d.id && hls.value.length && app.status.ready}
    <ExportHighlights from={exporting.from} count={hls.value.length} title={d.title || 'Untitled'}
      read={forExport} onclose={() => (exporting = null)} />
  {/if}
  {#if recover && d && !book}
    <RecoveredHighlights article={d} marks={hls.value} from={recover} onclose={() => (recover = null)} />
  {/if}
  {#if menu && d}
    <Popup label="Actions for {d.title}" from={menu} width={240} onclose={() => (menu = null)}>
      {#if searchable}<button type="button" class="option" onclick={() => choose(find)}><Icon name="search" size={20} />Find in article</button>{/if}
      <button type="button" class="option" aria-haspopup="dialog" onclick={() => choose(() => (related = more?.getBoundingClientRect() ?? null))}><Icon name="list" size={20} />Related articles</button>
      {#if hls.value.length && app.status.ready}
        <button type="button" class="option" aria-haspopup="dialog" onclick={() => choose(() => {
          if (more && d) exporting = { from: more.getBoundingClientRect(), id: d.id };
        })}><Icon name="download" size={20} />Export highlights</button>
      {/if}
      {#if copies.value}
        <button type="button" class="option" aria-haspopup="dialog" onclick={() => choose(() => (recover = more?.getBoundingClientRect() ?? null))}><Icon name="highlights" size={20} />Recovered highlights</button>
      {/if}
      {#if !book}<button type="button" class="option" onclick={() => choose(toggleSeen)}><Icon name={d.seen ? 'unseen' : 'check'} size={20} />{d.seen ? 'Mark as unseen' : 'Mark as seen'}</button>{/if}
      {#if pinned.value || (d.content_state !== 'none' && (d.kind !== 'pdf' || row?.html.trim()))}
        <button type="button" class="option" disabled={!pinned.ready} onclick={() => choose(togglePin)}><Icon name={pinned.value ? 'check' : 'download'} size={20} />{pinned.value ? 'Remove offline pin' : 'Pin text offline'}</button>
      {/if}
      {#if d.kind === 'pdf' && d.content_state === 'ready' && typeof pinned.value !== 'object'}
        <button type="button" class="option" disabled={!pinned.ready} onclick={() => choose(() => togglePin(true))}><Icon name="pages" size={20} />Save all PDF pages offline</button>
      {/if}
      <button type="button" class="option" onclick={() => choose(remove)}><Icon name="trash" size={20} />Delete</button>
    </Popup>
  {/if}
  {#if appearance}<Appearance from={appearance} onclose={() => (appearance = null)} />{/if}
  {#if editingHighlight}
    {#key editingHighlight.id}<HighlightEditor
      highlight={editingHighlight}
      anchor={editing!.rect}
      focusNote={editing!.focusNote}
      onclose={closeEditor}
    />{/key}
  {/if}
</div>

<style>
  /* Sliding the dock offscreen must not add its height to the reading distance. */
  .reader { min-height: 100dvh; min-width: 0; display: flex; flex-direction: column; overflow-y: clip; }
  .meter { position: sticky; top: 0; z-index: 12; height: 3px; margin-bottom: -3px; pointer-events: none; }
  .meter i { display: block; height: 100%; background: var(--enamel); transition: width 0.15s linear; }
  .top { container: controls / inline-size; position: sticky; top: 0; z-index: 10; display: flex; align-items: center; gap: 0.1rem; padding: calc(0.3rem + var(--safe-t)) calc(0.4rem + var(--safe-r)) 0.3rem calc(0.4rem + var(--edge-l)); background: var(--ground); border-bottom: 1px solid var(--rule); transition: transform 0.2s ease-out; }
  .tool { position: relative; padding: 0; width: 2.75rem; min-width: 44px; }
  .tool[aria-pressed='true'] { color: var(--enamel); }
  .count { position: absolute; top: 0.25rem; right: 0.15rem; font-size: 0.68rem; line-height: 1.05rem; min-width: 1.05rem; padding: 0 0.25rem; text-align: center; background: var(--enamel-soft); border-radius: 1rem; }
  .running { flex: 1; min-width: 0; padding: 0 min(0.6rem, 1.5%); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 0.92rem; font-weight: 560; color: var(--steel); opacity: 0; transition: opacity 0.15s; }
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
  .bound:has(.cover) { grid-template-columns: auto minmax(0, 1fr); grid-template-rows: 1fr auto; column-gap: clamp(1rem, 4cqi, 1.8rem); }
  .cover { grid-row: 1 / span 2; width: clamp(5.5rem, 20cqi, 9rem); height: auto; max-height: 14rem; object-fit: contain; border-radius: 0.25rem; border: 1px solid var(--rule); }
  .bound:has(.cover) h1 { align-self: end; font-size: clamp(1.35rem, 1rem + 2cqi, 2.4rem); }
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
  .margin[hidden] { display: none; }
  .bookmark { width: fit-content; max-width: calc(100% - 1rem); align-items: center; border-radius: 0.6rem; }
  .back { display: flex; margin: 0 auto 0.7rem; background: var(--raise); box-shadow: 0 6px 20px rgb(0 0 0 / 0.18); }

  @media (min-width: 1500px) {
    @container controls (min-width: 50rem) { .place span { display: inline; } }
  }
</style>
