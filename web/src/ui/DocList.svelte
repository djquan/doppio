<script lang="ts">
  import { onMount, tick } from 'svelte';
  import type { Document, Location } from '../api/types.ts';
  import { offer } from '../app/keyctx.ts';
  import { go } from '../app/router.ts';
  import DocRow from './DocRow.svelte';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';
  import type { Queue } from './queue.svelte.ts';
  import { markArticles, moveArticle } from './triage.ts';

  interface Props {
    queue: Queue;
    rows: Document[];
    label: string;
    /** Names of feeds, where a row should say which one it is from. */
    sources?: ReadonlyMap<string, string>;
  }
  let { queue, rows, label, sources }: Props = $props();

  let list = $state<HTMLElement>();
  let end = $state<HTMLElement>();
  let menu = $state.raw<{ doc: Document; from: DOMRect } | null>(null);
  const drawn = $derived(rows.slice(0, queue.limit));
  const menuAt = $derived(menu ? rows.findIndex((d) => d.id === menu!.doc.id) : -1);
  const unseenAbove = $derived(menuAt < 0 ? [] : rows.slice(0, menuAt).filter((d) => !d.seen));
  const unseenBelow = $derived(menuAt < 0 ? [] : rows.slice(menuAt + 1).filter((d) => !d.seen));

  const rowOf = (id: string) => list?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"]`);

  /** Real focus follows, so Enter opens the row and a screen reader reads it. */
  async function focusOn(id: string) {
    queue.focused = id;
    queue.reach(rows.findIndex((d) => d.id === id));
    await tick();
    const row = rowOf(id);
    row?.querySelector('a')?.focus({ preventScroll: true });
    row?.scrollIntoView({ block: 'nearest' });
  }

  function step(delta: 1 | -1) {
    if (!rows.length) return;
    const at = rows.findIndex((d) => d.id === queue.focused);
    void focusOn(rows[Math.min(rows.length - 1, Math.max(0, at + delta))]!.id);
  }

  /** The mouse says which row is meant. A link that still had focus would take the Enter key. */
  function point(id: string) {
    queue.focused = id;
    const active = document.activeElement;
    if (active instanceof HTMLElement && active.closest('.row') && !rowOf(id)?.contains(active)) active.blur();
  }

  /** Do something that may take a row out of the list, and go on with the row after it. */
  async function leaving(doc: Document, act: () => Promise<boolean>) {
    const at = rows.findIndex((d) => d.id === doc.id);
    const after = rows[at + 1] ?? rows[at - 1];
    const wasHere = queue.focused === doc.id || !!rowOf(doc.id)?.contains(document.activeElement);
    if ((await act()) && wasHere && after) await focusOn(after.id);
  }

  const move = (doc: Document, to: Location) => (doc.location === to ? undefined : leaving(doc, () => moveArticle(doc, to)));

  const mark = (docs: Document[], seen: boolean) => markArticles(docs, seen, queue);
  const toggle = (doc: Document) => {
    const leaves = queue.seen !== undefined && doc.seen === queue.seen;
    return leaves ? leaving(doc, () => mark([doc], !doc.seen)) : mark([doc], !doc.seen);
  };

  export const markAll = () => void mark(rows, true);

  const focusedDoc = () => rows.find((d) => d.id === queue.focused);
  const withFocused = (act: (doc: Document) => unknown) => {
    const doc = focusedDoc();
    if (doc) act(doc);
  };

  onMount(() => {
    scrollTo(0, queue.scroll);
    const row = queue.focused ? rowOf(queue.focused) : undefined;
    row?.scrollIntoView({ block: 'nearest' });
    if (document.activeElement === document.body) row?.querySelector('a')?.focus({ preventScroll: true });
    const scrolled = () => (queue.scroll = scrollY);
    addEventListener('scroll', scrolled, { passive: true });
    const more = new IntersectionObserver((seen) => seen.some((s) => s.isIntersecting) && queue.reach(queue.limit), { rootMargin: '1200px' });
    more.observe(end!);
    const withdraw = offer({
      list: {
        move: step,
        open: () => withFocused((d) => go(`#/read/${d.id}`)),
        move_to: (to) => withFocused((d) => move(d, to)),
        toggleSeen: () => withFocused(toggle),
        allSeen: markAll,
      },
    });
    return () => {
      removeEventListener('scroll', scrolled);
      more.disconnect();
      withdraw();
    };
  });

  /** Is there a list of only this article's feed to go to? */
  const elsewhere = (d: Document) => !!d.subscription_id && !!sources?.has(d.subscription_id) && !queue.href.startsWith(`#/feed/${d.subscription_id}`);

  /** Close the menu first, so focus is back in the list before the row leaves it. */
  function choose(act: (on: { doc: Document; above: Document[]; below: Document[] }) => unknown) {
    const on = { doc: menu!.doc, above: unseenAbove, below: unseenBelow };
    menu = null;
    void tick().then(() => act(on));
  }
</script>

<ul class="list" aria-label={label} bind:this={list}>
  {#each drawn as doc (doc.id)}
    <DocRow
      {doc}
      source={doc.subscription_id ? sources?.get(doc.subscription_id) : undefined}
      focused={doc.id === queue.focused}
      onmove={(to) => void move(doc, to)}
      onseen={() => void toggle(doc)}
      onmenu={(from) => (menu = { doc, from })}
      onpoint={() => point(doc.id)}
      onfocus={() => (queue.focused = doc.id)}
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
    {#if unseenAbove.length}<button type="button" class="option" onclick={() => choose((on) => mark(on.above, true))}><Icon name="up" size={20} />Mark all above as seen</button>{/if}
    {#if unseenBelow.length}<button type="button" class="option" onclick={() => choose((on) => mark(on.below, true))}><Icon name="down" size={20} />Mark all below as seen</button>{/if}
    {#if doc.url || elsewhere(doc)}<hr />{/if}
    {#if doc.url}<a class="option" href={doc.url} target="_blank" rel="noopener noreferrer" onclick={() => (menu = null)}><Icon name="open" size={20} />Open original</a>{/if}
    {#if elsewhere(doc)}<a class="option" href={`#/feed/${doc.subscription_id}`}><Icon name="feed" size={20} />Only {sources?.get(doc.subscription_id!)}</a>{/if}
  </Popup>
{/snippet}

<style>
  .about { padding: 0.4rem 0.8rem 0.5rem; font-size: 0.9rem; color: var(--steel); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
