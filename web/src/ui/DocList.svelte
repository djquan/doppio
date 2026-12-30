<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { fromStore } from 'svelte/store';
  import type { Document, Location } from '../api/types.ts';
  import { offer, screenActions } from '../app/keyctx.ts';
  import { go, hrefFor, route, setListHere } from '../app/router.ts';
  import type { Story } from '../lib/stories.ts';
  import DocRow from './DocRow.svelte';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';
  import type { Queue } from './queue.svelte.ts';
  import { askToDelete, deleteArticle, markArticles, moveArticle } from './triage.ts';

  interface Props {
    queue: Queue;
    rows: Document[];
    label: string;
    /** What a row says about where it is from. */
    origin: (d: Document) => string;
    /** Names of feeds, when the list has articles of more than one. */
    sources?: ReadonlyMap<string, string>;
    stories?: ReadonlyMap<string, Story>;
  }
  let { queue, rows, label, origin, sources, stories }: Props = $props();

  let list = $state<HTMLElement>();
  let end = $state<HTMLElement>();
  let menu = $state.raw<{ doc: Document; from: DOMRect } | null>(null);
  const drawn = $derived(rows.slice(0, queue.limit));
  const menuAt = $derived(menu ? rows.findIndex((d) => d.id === menu!.doc.id) : -1);
  const matches = $derived(menu ? stories?.get(menu.doc.id)?.articles.filter((article) => !article.seen) ?? [] : []);
  const unseenAbove = $derived(menuAt < 0 ? [] : rows.slice(0, menuAt).filter((d) => !d.seen));
  const unseenBelow = $derived(menuAt < 0 ? [] : rows.slice(menuAt + 1).filter((d) => !d.seen));

  /** The article beside the list. The list scrolls by itself then, and otherwise with the page. */
  const at = fromStore(route);
  const open = $derived(at.current.name === 'read' ? at.current.id : null);

  const rowOf = (id: string | null) => (id ? list?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`) : null);
  const pane = () => list?.closest<HTMLElement>('[data-pane]');

  /** Below the header, and with the rows around it in sight. `scrollIntoView` would also move the article. */
  const ABOVE = 150;
  const BELOW = 110;
  function reveal(row: HTMLElement | null | undefined) {
    const box = pane();
    if (!box || !row) return row?.scrollIntoView({ block: 'nearest' });
    const { top, bottom } = row.getBoundingClientRect();
    if (top < ABOVE) box.scrollTop += top - ABOVE;
    else if (bottom > innerHeight - BELOW) box.scrollTop += bottom - innerHeight + BELOW;
  }

  /** Real focus follows, so Enter opens the row and a screen reader reads it. */
  async function focusOn(id: string) {
    queue.focused = id;
    queue.reach(rows.findIndex((d) => d.id === id));
    await tick();
    const row = rowOf(id);
    row?.querySelector('a')?.focus({ preventScroll: true });
    reveal(row);
  }

  function step(delta: 1 | -1) {
    if (!rows.length) return;
    const at = rows.findIndex((d) => d.id === queue.focused);
    void focusOn(rows[Math.min(rows.length - 1, Math.max(0, at + delta))]!.id);
  }

  /** The mouse says which row is meant. A link that still had focus would take the Enter key. */
  function point(id: string) {
    if (open) return;
    queue.focused = id;
    const active = document.activeElement;
    if (active instanceof HTMLElement && active.closest('.row') && !rowOf(id)?.contains(active)) active.blur();
  }

  /** Do something that may take a row out of the list, and go on with the row after it. */
  async function leaving(doc: Document, act: () => Promise<boolean>) {
    const at = rows.findIndex((d) => d.id === doc.id);
    const after = rows[at + 1] ?? rows[at - 1];
    const within = rowOf(doc.id)?.contains(document.activeElement);
    // Beside an open article only the keyboard works in the list. A press of the mouse goes back to reading.
    const wasHere = open ? within && document.activeElement!.matches(':focus-visible') : within || queue.focused === doc.id;
    if ((await act()) && wasHere && after) await focusOn(after.id);
  }

  function move(doc: Document, to: Location) {
    if (doc.location === to) return;
    // The article itself knows what to open after it.
    const reader = doc.id === open ? screenActions.get().reader : undefined;
    return reader && to !== 'feed' ? reader.move_to(to) : leaving(doc, () => moveArticle(doc, to));
  }

  const mark = (docs: Document[], seen: boolean) => markArticles(docs, seen, queue);
  const toggle = (doc: Document) => {
    const leaves = queue.seen !== undefined && doc.seen === queue.seen;
    return leaves ? leaving(doc, () => mark([doc], !doc.seen)) : mark([doc], !doc.seen);
  };

  const remove = (doc: Document) => {
    const reader = doc.id === open ? screenActions.get().reader : undefined;
    return reader ? reader.remove() : askToDelete(doc, () => void leaving(doc, () => deleteArticle(doc)));
  };

  export const markAll = () => void mark(rows, true);

  const focusedDoc = () => rows.find((d) => d.id === queue.focused);
  const withFocused = (act: (doc: Document) => unknown) => {
    const doc = focusedDoc();
    if (doc) act(doc);
  };

  const show = (doc: Document) => go(hrefFor({ name: 'read', id: doc.id }), { replace: !!open });

  let shown: string | null | undefined;
  async function follow(now: string | null) {
    const was = shown;
    shown = now;
    queue.reach(rows.findIndex((d) => d.id === (now ?? queue.focused)));
    if (!now) setListHere(queue.id);
    if (was === undefined && !now) scrollTo(0, queue.scroll);
    await tick();
    const row = rowOf(now ?? queue.focused);
    // When an article opens or closes, the list stays where it is on screen.
    if (was === undefined || !was === !now) reveal(row);
    if (!now && document.activeElement === document.body) row?.querySelector('a')?.focus({ preventScroll: true });
  }
  $effect(() => {
    const now = open;
    untrack(() => void follow(now));
  });

  $effect(() => {
    const more = new IntersectionObserver((seen) => seen.some((s) => s.isIntersecting) && queue.reach(queue.limit), { root: open ? pane() : null, rootMargin: '1200px' });
    more.observe(end!);
    return () => more.disconnect();
  });

  onMount(() => {
    const scrolled = () => void (open || (queue.scroll = scrollY));
    addEventListener('scroll', scrolled, { passive: true });
    return () => removeEventListener('scroll', scrolled);
  });
  onMount(() =>
    offer('list', {
      move: step,
      open: () => withFocused(show),
      move_to: (to) => withFocused((d) => move(d, to)),
      toggleSeen: () => withFocused(toggle),
      allSeen: markAll,
      remove: () => withFocused(remove),
    }),
  );

  /** Is there a list of only this article's feed to go to? */
  const elsewhere = (d: Document) => !!d.subscription_id && !!sources?.has(d.subscription_id) && !queue.href.startsWith(`#/feed/${d.subscription_id}`);

  /** Close the menu first, so focus is back in the list before the row leaves it. */
  function choose(act: (on: { doc: Document; above: Document[]; below: Document[]; matches: Document[] }) => unknown) {
    const on = { doc: menu!.doc, above: unseenAbove, below: unseenBelow, matches };
    menu = null;
    void tick().then(() => act(on));
  }
</script>

<ul class={['list', drawn.some((d) => d.image_url) && 'pictures']} aria-label={label} bind:this={list}>
  {#each drawn as doc (doc.id)}
    <DocRow
      {doc}
      origin={origin(doc)}
      story={stories?.get(doc.id)}
      focused={!open && doc.id === queue.focused}
      current={doc.id === open}
      onmove={(to) => void move(doc, to)}
      onseen={() => void toggle(doc)}
      onmenu={(from) => (menu = { doc, from })}
      onpoint={() => point(doc.id)}
      onfocus={() => void (open || (queue.focused = doc.id))}
    />
  {/each}
</ul>
<div bind:this={end} hidden={drawn.length === rows.length}></div>

{#if menu}
  {@render actions(menu.doc, menu.from)}
{/if}

{#snippet actions(doc: Document, from: DOMRect)}
  <Popup label="Actions for {doc.title}" {from} onclose={() => (menu = null)}>
    <p class="about">{doc.title}</p>
    {#if doc.location !== 'inbox'}<button type="button" class="option" onclick={() => choose((on) => move(on.doc, 'inbox'))}><Icon name="inbox" size={20} />Move to inbox</button>{/if}
    {#if doc.location !== 'later'}<button type="button" class="option" onclick={() => choose((on) => move(on.doc, 'later'))}><Icon name="later" size={20} />Read later</button>{/if}
    {#if doc.location !== 'archive'}<button type="button" class="option" onclick={() => choose((on) => move(on.doc, 'archive'))}><Icon name="archive" size={20} />Archive</button>{/if}
    <hr />
    <button type="button" class="option" onclick={() => choose((on) => toggle(on.doc))}><Icon name={doc.seen ? 'unseen' : 'check'} size={20} />{doc.seen ? 'Mark as unseen' : 'Mark as seen'}</button>
    {#if matches.length > 1}
      <button type="button" class="option" onclick={() => choose((on) => mark(on.matches, true))}><Icon name="checks" size={20} />Mark {matches.length === 2 ? 'both' : matches.length} matches as seen</button>
    {/if}
    {#if unseenAbove.length}<button type="button" class="option" onclick={() => choose((on) => mark(on.above, true))}><Icon name="up" size={20} />Mark all above as seen</button>{/if}
    {#if unseenBelow.length}<button type="button" class="option" onclick={() => choose((on) => mark(on.below, true))}><Icon name="down" size={20} />Mark all below as seen</button>{/if}
    {#if doc.url || elsewhere(doc)}<hr />{/if}
    {#if doc.url}<a class="option" href={doc.url} target="_blank" rel="noopener noreferrer" onclick={() => (menu = null)}><Icon name="open" size={20} />Open original</a>{/if}
    {#if elsewhere(doc)}<a class="option" href={`#/feed/${doc.subscription_id}`}><Icon name="feed" size={20} />Only {sources?.get(doc.subscription_id!)}</a>{/if}
    <hr />
    <button type="button" class="option" onclick={() => choose((on) => remove(on.doc))}><Icon name="trash" size={20} />Delete</button>
  </Popup>
{/snippet}

<style>
  .about { padding: 0.4rem 0.8rem 0.5rem; font-size: 0.9rem; color: var(--steel); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
