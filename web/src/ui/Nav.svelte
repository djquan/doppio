<script lang="ts">
  import type { Subscription } from '../api/types.ts';
  import type { NavKind } from '../app/layout.svelte.ts';
  import type { Route } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { allSubscriptions, unseenCounts, type Counts } from '../replica/queries.ts';
  import { live } from '../app/live.svelte.ts';
  import Icon, { type IconName } from './Icon.svelte';
  import Brand from './Brand.svelte';
  import FeedTree from './FeedTree.svelte';
  import Popup from './Popup.svelte';
  import { refreshList } from './queue.svelte.ts';

  interface Props {
    kind: NavKind;
    /** While reading on a phone, the article has its own bar here. */
    hidden: boolean;
    /** Where the person is. Beside an open article, that is the list. */
    at: Route;
  }
  let { kind, hidden, at }: Props = $props();

  const status = $derived(app.status);

  // Counting every partial download would scan the growing library once per sync page.
  const ready = $derived(status.ready && !hidden);
  const empty: Counts = { inbox: 0, later: 0, feed: 0, bySubscription: {} };
  const counts = live(() => ready, async (r, loaded, current) => (loaded ? unseenCounts(r.db, current) : empty), empty);
  const subs = live(() => 0, (r) => allSubscriptions(r.db), [] as Subscription[]);

  interface Item { href: string; label: string; icon: IconName; name: string; count?: () => number }
  const items: Item[] = [
    { href: '#/inbox', label: 'Inbox', icon: 'inbox', name: 'inbox', count: () => counts.value.inbox },
    { href: '#/later', label: 'Later', icon: 'later', name: 'later', count: () => counts.value.later },
    { href: '#/feed', label: 'Feed', icon: 'feed', name: 'feed', count: () => counts.value.feed },
    { href: '#/highlights', label: 'Highlights', icon: 'highlights', name: 'highlights' },
  ];
  const more: Item[] = [
    { href: '#/archive', label: 'Archive', icon: 'archive', name: 'archive' },
    { href: '#/search', label: 'Search', icon: 'search', name: 'search' },
    { href: '#/settings/feeds', label: 'Settings', icon: 'settings', name: 'settings' },
  ];

  function active(i: Item): boolean {
    const name = at.name === 'review' ? 'highlights' : at.name;
    return at.name === 'list' ? at.place === i.name : name === i.name;
  }

  let menuOpen = $state(false);
  const moreActive = $derived(more.some(active));
</script>

{#snippet place(i: Item)}
  <a href={i.href} aria-current={active(i) ? 'page' : undefined} onclick={() => location.hash === i.href && refreshList()}>
    <Icon name={i.icon} />
    <span class="label">{i.label}</span>
    {#if i.count && i.count() > 0}<span class="count num" aria-label="{i.count()} unseen">{i.count()}</span>{/if}
  </a>
{/snippet}

<nav class={['nav', kind]} {hidden} aria-label="Places">
  {#if kind !== 'tabs'}
    <a class="brand" href="#/inbox" aria-label="Doppio, go to the inbox"><Brand /><span>Doppio</span></a>
  {/if}
  <ul class="main">
    {#each items as i (i.href)}
      <li>
        {@render place(i)}
        {#if kind === 'sidebar' && i.name === 'feed' && subs.value.length}
          <div class="feeds"><FeedTree subs={subs.value} unseen={counts.value.bySubscription} current={at} /></div>
        {/if}
      </li>
    {/each}
    {#if kind === 'tabs'}
      <li>
        <button type="button" class="more" aria-haspopup="dialog" aria-current={moreActive ? 'page' : undefined} onclick={() => (menuOpen = true)}>
          <Icon name="more" />
          <span class="label">More</span>
        </button>
      </li>
    {:else}
      <li class="line" role="presentation"><hr /></li>
      {#each more as i (i.href)}<li>{@render place(i)}</li>{/each}
    {/if}
  </ul>
  {#if status.phase === 'offline'}
    <p class="state" role="status" title="Offline. Changes are kept here."><Icon name="offline" size={18} /><span>Offline. Changes are kept here.</span></p>
  {:else if status.pending > 0 && status.phase !== 'signed-out'}
    <p class="state num" role="status" title="Changes to send">{status.pending}<span> {status.pending === 1 ? 'change' : 'changes'} to send</span></p>
  {/if}
</nav>

{#if kind === 'tabs' && menuOpen}
  <Popup label="More places" onclose={() => (menuOpen = false)}>
    {#each more as i (i.href)}
      <a class="option" href={i.href} aria-current={active(i) ? 'page' : undefined} onclick={() => (menuOpen = false)}><Icon name={i.icon} />{i.label}</a>
    {/each}
  </Popup>
{/if}

<style>
  .nav { position: fixed; z-index: 20; }
  .nav[hidden] { display: none; }
  .main a, .more { position: relative; text-decoration: none; }
  .count { background: var(--enamel); color: var(--on-enamel); border-radius: 1rem; font-size: 0.68rem; line-height: 1.15rem; min-width: 1.15rem; padding: 0 0.3rem; text-align: center; }
  .main a[aria-current='page']::before { content: ''; position: absolute; background: var(--enamel); }

  .tabs { inset: auto 0 0; background: var(--surface); border-top: 1px solid var(--rule); padding-bottom: var(--safe-b); padding-inline: var(--safe-l) var(--safe-r); }
  .tabs .main { container-type: inline-size; display: grid; grid-template-columns: repeat(5, 1fr); }
  .tabs .label { overflow-wrap: normal; font-size: min(0.72rem, 5.6cqi); }
  .tabs .main a, .more { display: grid; justify-items: center; align-content: center; gap: 0.1rem; min-height: var(--nav-h); width: 100%; color: var(--steel); font-size: 0.72rem; font-weight: 560; }
  .tabs :is(.main a, .more)[aria-current='page'] { color: var(--ink); }
  .tabs :is(.main a, .more)[aria-current='page']::before { content: ''; position: absolute; background: var(--enamel); top: 0; left: 28%; right: 28%; height: 3px; border-radius: 0 0 3px 3px; }
  .tabs .count { position: absolute; top: 0.1rem; right: max(0px, 50% - 1.65rem); }
  .tabs .state { display: none; }

  .rail, .sidebar { inset: 0 auto 0 0; width: var(--nav-w); display: flex; flex-direction: column; border-right: 1px solid var(--rule); background: var(--ground); padding-top: var(--safe-t); padding-bottom: var(--safe-b); padding-left: var(--safe-l); }
  .brand { display: flex; align-items: center; text-decoration: none; font-weight: 700; font-size: 1.25rem; letter-spacing: -0.01em; }
  .rail .main, .sidebar .main { display: flex; flex-direction: column; min-height: 0; overflow-y: auto; scrollbar-width: none; }
  .line hr { border: 0; border-top: 1px solid var(--rule); }

  .rail { gap: 0.4rem; }
  .rail .brand { justify-content: center; padding: 0.7rem 0 0.2rem; }
  .rail .brand span { display: none; }
  .rail .main { gap: 0.15rem; padding: 0 0.35rem; }
  .rail .main a { display: grid; justify-items: center; align-content: center; gap: 0.15rem; min-height: 3.4rem; border-radius: 0.5rem; color: var(--steel); font-size: 0.7rem; font-weight: 560; }
  .rail .main a:hover { background: var(--enamel-soft); color: var(--ink); }
  .rail .main a[aria-current='page'] { background: var(--enamel-soft); color: var(--ink); }
  .rail .main a[aria-current='page']::before { left: -0.35rem; top: 0.8rem; bottom: 0.8rem; width: 3px; border-radius: 0 3px 3px 0; }
  .rail .count { position: absolute; top: 0.25rem; left: calc(50% + 0.35rem); }
  .rail .line hr { margin: 0.3rem 0.8rem; }
  .rail .state { margin: auto 0 0.6rem; display: grid; justify-items: center; color: var(--steel); font-size: 0.8rem; }
  .rail .state span { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  /* A phone on its side has room for the icons, not for their names. */
  @media (max-height: 480px) {
    .rail .brand { display: none; }
    .rail .main { padding-top: 0.3rem; gap: 0; }
    .rail .main a { min-height: 2.75rem; }
    .rail .label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }

  .sidebar { gap: 1.2rem; padding-block: calc(1.1rem + var(--safe-t)) calc(1.1rem + var(--safe-b)); padding-inline: calc(0.8rem + var(--safe-l)) 0.8rem; }
  .sidebar .brand { gap: 0.6rem; padding: 0 0.6rem; }
  .sidebar .main { gap: 0.1rem; margin-inline: -0.3rem; padding-inline: 0.3rem; }
  .sidebar .main li > a { display: flex; align-items: center; gap: 0.75rem; min-height: 2.5rem; padding: 0 0.6rem; font-size: 0.95rem; border-radius: 0.45rem; }
  .sidebar .main li > a:hover { background: var(--enamel-soft); }
  .sidebar .main li > a[aria-current='page'] { background: var(--enamel-soft); font-weight: 650; }
  .sidebar .main li > a[aria-current='page']::before { top: 0.5rem; bottom: 0.5rem; left: 0; width: 3px; border-radius: 0 3px 3px 0; }
  .sidebar .count { margin-left: auto; }
  .sidebar .feeds { padding: 0.1rem 0 0.4rem 1rem; }
  .sidebar .line hr { margin: 0.5rem 0.6rem; }
  .sidebar .state { margin-top: auto; padding: 0 0.6rem; font-size: 0.85rem; color: var(--steel); display: flex; align-items: center; gap: 0.4rem; }
</style>
