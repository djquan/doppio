<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { fromStore } from 'svelte/store';
  import { layout } from '../app/layout.svelte.ts';
  import { reading } from '../app/prefs.ts';
  import { cameFrom, go, hrefFor, parseRoute, route, spot, type Route } from '../app/router.ts';
  import ListScreen from './ListScreen.svelte';
  import Nav from './Nav.svelte';
  import ScreenMissing from './ScreenMissing.svelte';
  import { queueOf } from './queue.svelte.ts';

  const Reader = () => import('./Reader.svelte');
  const FeedScreen = () => import('./FeedScreen.svelte');
  const Highlights = () => import('./HighlightsScreen.svelte');
  const Review = () => import('./ReviewScreen.svelte');
  const Search = () => import('./SearchScreen.svelte');
  const Settings = () => import('./SettingsScreen.svelte');

  const at = fromStore(route);
  const prefs = fromStore(reading);

  const open = $derived.by(() => {
    const r = at.current;
    if (r.name !== 'read') return null;
    const queue = untrack(() => queueOf(r.id));
    return { ...r, queue, from: queue?.href ?? cameFrom() };
  });
  /** Another highlight in the same article is not another article. */
  const openId = $derived(open?.id);
  const beside = $derived(!!open?.from && layout.split && prefs.current.beside);
  /** What is on screen next to the article, or instead of one. */
  const side = $derived<Route | null>(!open ? at.current : beside ? parseRoute(open.from!) : null);
  /** A person who hides the list wants to see the article and little else. */
  const nav = $derived(open?.from && !prefs.current.beside && layout.nav === 'sidebar' ? 'rail' : layout.nav);

  /** One screen per list. Search and settings stay while their address changes. */
  const keyOf = (r: Route) => (r.name === 'list' || r.name === 'feed' ? hrefFor(r) : r.name);

  $effect.pre(() => {
    document.documentElement.dataset.nav = nav;
    return () => delete document.documentElement.dataset.nav;
  });

  let pane = $state<HTMLElement>();

  /** However many articles are opened beside a list, the way back stays one step. */
  function onclick(e: MouseEvent) {
    if (!beside || e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const href = (e.target as Element).closest('a')?.getAttribute('href');
    if (!href?.startsWith('#/read/')) return;
    e.preventDefault();
    go(href, { replace: true });
  }

  /**
   * The list gets another width when an article opens beside it or closes, and scrolls by itself or
   * with the page. The link to that article stays where it is on screen.
   */
  let kept: { href: string; y: number } | null = null;
  let read = '';
  /** How far down the page a person was on each screen. A list of articles knows this by itself. */
  const spots = new Map<string, number>();
  let here = '';
  let stop = () => {};
  onMount(() => {
    // Start the reading font with the library so the first article can open at its final line breaks.
    const font = getComputedStyle(document.documentElement).getPropertyValue('--font-read');
    void document.fonts.load(`1em ${font}`).catch(() => {});
    const off = route.subscribe((r) => {
      stop();
      if (here) spots.set(here, scrollY);
      const href = r.name === 'read' ? hrefFor(r) : read;
      read = r.name === 'read' ? href : '';
      const y = href && linkTo(href)?.getBoundingClientRect().top;
      kept = typeof y === 'number' ? { href, y } : null;
      const now = spot();
      here = r.name === 'search' || r.name === 'highlights' || r.name === 'settings' ? now.name : '';
      const to = here && now.again && !kept ? spots.get(here) : undefined;
      if (to) stop = scrollOnceThere(to);
    });
    return () => (stop(), off());
  });
  /** What a screen shows comes from storage, a moment after the screen itself. */
  function scrollOnceThere(to: number): () => void {
    const ro = new ResizeObserver(() => {
      if (document.documentElement.scrollHeight - innerHeight < to) return;
      scrollTo(0, to);
      done();
    });
    const late = setTimeout(() => done(), 2000);
    const done = () => (clearTimeout(late), ro.disconnect());
    ro.observe(document.getElementById('main')!);
    return done;
  }
  const linkTo = (href: string) => pane?.querySelector<HTMLElement>(`a[href="${CSS.escape(href)}"]`);
  let was: boolean | undefined;
  $effect(() => {
    const now = beside;
    if (was !== undefined && was !== now && kept) {
      const { href, y } = kept;
      void tick().then(() => {
        const by = (linkTo(href)?.getBoundingClientRect().top ?? y) - y;
        if (now) return void pane?.scrollBy(0, by);
        scrollBy(0, by);
        if (document.activeElement === document.body) linkTo(href)?.focus({ preventScroll: true });
      });
    }
    was = now;
  });
</script>

<Nav kind={nav} hidden={nav === 'tabs' && !!open} at={side ?? at.current} />
<main id="main" class={['panes', beside && 'beside']} tabindex="-1">
  {#if side}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="side" data-pane={beside ? '' : undefined} bind:this={pane} {onclick}>
      {#key keyOf(side)}
        {#if side.name === 'list'}
          <ListScreen place={side.place} />
        {:else if side.name === 'feed'}
          {#await FeedScreen() then m}<m.default sub={side.sub} folder={side.folder} seen={side.seen} />{:catch}<ScreenMissing />{/await}
        {:else if side.name === 'highlights'}
          {#await Highlights() then m}<m.default tag={side.tag} />{:catch}<ScreenMissing />{/await}
        {:else if side.name === 'review'}
          {#await Review() then m}<m.default />{:catch}<ScreenMissing />{/await}
        {:else if side.name === 'search'}
          {#await Search() then m}<m.default q={side.q} scope={side.scope} />{:catch}<ScreenMissing />{/await}
        {:else if side.name === 'settings'}
          {#await Settings() then m}<m.default tab={side.tab} />{:catch}<ScreenMissing />{/await}
        {:else}
          <ListScreen place="inbox" />
        {/if}
      {/key}
    </div>
  {/if}
  {#if open}
    {#key openId}
      {#await Reader() then m}<m.default id={openId!} highlight={open.highlight} queue={open.queue} from={open.from} {beside} />{:catch}<ScreenMissing />{/await}
    {/key}
  {/if}
</main>

<style>
  .panes { min-height: 100dvh; margin-left: var(--nav-w); outline: none; }
  .side { container: side / inline-size; padding: 0 var(--safe-r) calc(var(--nav-h) + var(--safe-b) + 1rem) var(--edge-l); }
  .beside { --list-w: min(50%, clamp(19.5rem, 26vw, 27rem)); display: grid; grid-template-columns: var(--list-w) minmax(0, 1fr); align-items: start; }
  .beside .side { position: sticky; top: 0; height: 100dvh; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: thin; scrollbar-color: var(--rule) transparent; border-right: 1px solid var(--rule); padding-right: 0; }
  /* Half open like a book, the list lies on the left half and the article on the right one. */
  @media (horizontal-viewport-segments: 2) {
    .beside { --list-w: calc(env(viewport-segment-right 0 0, 50vw) - var(--nav-w)); column-gap: calc(env(viewport-segment-left 1 0, 50vw) - env(viewport-segment-right 0 0, 50vw)); }
  }
</style>
