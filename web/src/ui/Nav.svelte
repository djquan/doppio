<script lang="ts">
  import type { Subscription } from '../api/types.ts';
  import { app } from '../app/session.svelte.ts';
  import { route } from '../app/router.ts';
  import { allSubscriptions, unseenCounts, type Counts } from '../replica/queries.ts';
  import { live } from '../app/live.svelte.ts';
  import Icon, { type IconName } from './Icon.svelte';
  import Brand from './Brand.svelte';
  import FeedTree from './FeedTree.svelte';
  import { refreshList } from './queue.svelte.ts';
  import { fromStore } from 'svelte/store';

  /** While reading on a phone, the article has its own bar here. */
  let { reading }: { reading: boolean } = $props();

  const current = fromStore(route);
  const status = $derived(app.status);

  const counts = live(() => 0, (r) => unseenCounts(r.db), { inbox: 0, later: 0, feed: 0, bySubscription: {} } as Counts);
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
    const r = current.current;
    if (r.name === 'list') return r.place === i.name;
    return r.name === i.name;
  }

  let menuOpen = $state(false);
  const moreActive = $derived(more.some(active));
</script>

<nav class={['nav', reading && 'reading']} aria-label="Places">
  <a class="brand" href="#/inbox" aria-label="Doppio, go to the inbox">
    <Brand />
    <span>Doppio</span>
  </a>
  <ul class="main">
    {#each items as i (i.href)}
      <li>
        <a href={i.href} aria-current={active(i) ? 'page' : undefined} onclick={() => location.hash === i.href && refreshList()}>
          <Icon name={i.icon} />
          <span class="label">{i.label}</span>
          {#if i.count && i.count() > 0}<span class="count num" aria-label="{i.count()} unseen">{i.count()}</span>{/if}
        </a>
        {#if i.name === 'feed' && subs.value.length}
          <div class="feeds"><FeedTree subs={subs.value} unseen={counts.value.bySubscription} current={current.current} /></div>
        {/if}
      </li>
    {/each}
    <li class="rail-only"><hr /></li>
    {#each more as i (i.href)}
      <li class="rail-only">
        <a href={i.href} aria-current={active(i) ? 'page' : undefined}>
          <Icon name={i.icon} />
          <span class="label">{i.label}</span>
        </a>
      </li>
    {/each}
    <li class="phone-only">
      <button type="button" class="more" aria-expanded={menuOpen} aria-controls="more-menu" aria-current={moreActive ? 'page' : undefined} onclick={() => (menuOpen = !menuOpen)}>
        <Icon name="more" />
        <span class="label">More</span>
      </button>
    </li>
  </ul>
  {#if status.phase === 'offline'}
    <p class="state" role="status">Offline. Changes are kept here.</p>
  {:else if status.pending > 0 && status.phase !== 'signed-out'}
    <p class="state num" role="status">{status.pending} {status.pending === 1 ? 'change' : 'changes'} to send</p>
  {/if}
  {#if menuOpen}
    <ul id="more-menu" class="menu phone-only">
      {#each more as i (i.href)}
        <li><a href={i.href} onclick={() => (menuOpen = false)}><Icon name={i.icon} /> {i.label}</a></li>
      {/each}
    </ul>
  {/if}
</nav>

<style>
  .nav { position: fixed; z-index: 20; left: 0; right: 0; bottom: 0; background: var(--surface); border-top: 1px solid var(--rule); padding-bottom: var(--safe-b); padding-inline: var(--safe-l) var(--safe-r); }
  .nav.reading { display: none; }
  .brand, .rail-only, .state, .feeds { display: none; }
  .main { display: grid; grid-template-columns: repeat(5, 1fr); }
  .main li > a, .more { display: grid; justify-items: center; align-content: center; gap: 0.1rem; min-height: var(--nav-h); width: 100%; text-decoration: none; color: var(--steel); font-size: 0.72rem; font-weight: 560; position: relative; }
  .main li > a[aria-current='page'], .more[aria-current='page'] { color: var(--ink); }
  .main li > a[aria-current='page']::before { content: ''; position: absolute; top: 0; left: 28%; right: 28%; height: 3px; background: var(--enamel); border-radius: 0 0 3px 3px; }
  .count { position: absolute; top: 0.3rem; left: calc(50% + 0.5rem); font-size: 0.68rem; min-width: 1.15rem; padding: 0 0.3rem; text-align: center; background: var(--enamel); color: var(--on-enamel); border-radius: 1rem; line-height: 1.15rem; }
  .menu { position: absolute; right: 0.5rem; bottom: calc(var(--nav-h) + var(--safe-b) + 0.4rem); background: var(--raise); border: 1px solid var(--rule); border-radius: 0.6rem; box-shadow: 0 10px 30px rgb(0 0 0 / 0.18); min-width: 12rem; padding: 0.3rem; }
  .menu a { display: flex; gap: 0.7rem; align-items: center; min-height: 2.75rem; padding: 0 0.8rem; text-decoration: none; border-radius: 0.4rem; }
  .menu a:hover { background: var(--enamel-soft); }

  @media (min-width: 900px) {
    .nav { top: 0; right: auto; width: 14.5rem; border-top: 0; border-right: 1px solid var(--rule); padding: 1.1rem 0.8rem; display: flex; flex-direction: column; gap: 1.2rem; background: var(--ground); }
    .brand { display: flex; align-items: center; gap: 0.6rem; text-decoration: none; font-weight: 700; font-size: 1.25rem; letter-spacing: -0.01em; padding: 0 0.6rem; }
    .nav.reading { display: flex; }
    .main { display: flex; flex-direction: column; gap: 0.1rem; min-height: 0; overflow-y: auto; margin-inline: -0.3rem; padding-inline: 0.3rem; }
    .feeds { display: block; padding: 0.1rem 0 0.4rem 1rem; }
    .main li > a { display: flex; justify-content: flex-start; align-items: center; gap: 0.75rem; min-height: 2.5rem; padding: 0 0.6rem; font-size: 0.95rem; border-radius: 0.45rem; color: var(--ink); }
    .main li > a:hover { background: var(--enamel-soft); }
    .main li > a[aria-current='page'] { background: var(--enamel-soft); font-weight: 650; }
    .main li > a[aria-current='page']::before { top: 0.5rem; bottom: 0.5rem; left: 0; right: auto; width: 3px; height: auto; border-radius: 0 3px 3px 0; }
    .count { position: static; margin-left: auto; }
    .rail-only { display: list-item; }
    .rail-only hr { border: 0; border-top: 1px solid var(--rule); margin: 0.5rem 0.6rem; }
    .phone-only { display: none; }
    .state { display: block; margin-top: auto; padding: 0 0.6rem; font-size: 0.85rem; color: var(--steel); }
  }
</style>
