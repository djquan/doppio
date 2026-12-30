<script lang="ts">
  import type { Document, Subscription } from '../api/types.ts';
  import { layout } from '../app/layout.svelte.ts';
  import { live } from '../app/live.svelte.ts';
  import { go, hrefFor } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { isNewsletter, nameOf } from '../lib/feeds.ts';
  import { siteOf } from '../lib/format.ts';
  import { groupStories, storiesById } from '../lib/stories.ts';
  import type { Counts } from '../replica/counts.ts';
  import { allSubscriptions, unseenCounts } from '../replica/queries.ts';
  import BulkActions from './BulkActions.svelte';
  import DocList from './DocList.svelte';
  import FeedEditor from './FeedEditor.svelte';
  import FeedTree from './FeedTree.svelte';
  import FilterArticles from './FilterArticles.svelte';
  import FilterSummary from './FilterSummary.svelte';
  import Icon from './Icon.svelte';
  import Incoming from './Incoming.svelte';
  import Popup from './Popup.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import { queueAt, queueRows } from './queue.svelte.ts';

  /** One screen shows one list for its whole life. */
  let { sub, folder, seen = false }: { sub?: string; folder?: string; seen?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  const here = { name: 'feed', sub, folder, seen: seen || undefined } as const;
  const queue = queueAt(hrefFor(here), 'feed', !!here.seen);
  const synced = $derived(app.status.ready);
  const subs = live(() => synced, (r) => allSubscriptions(r.db), [] as Subscription[]);
  const found = queueRows(
    () => queue,
    () => {
      if (sub) return (d: Document) => d.subscription_id === sub;
      if (!folder) return () => true;
      if (!subs.ready) return null;
      const inside = new Set(subs.value.filter((s) => s.folder === folder).map((s) => s.id));
      return (d: Document) => !!d.subscription_id && inside.has(d.subscription_id);
    },
    here.sub ? undefined : groupStories,
  );
  const stories = $derived(sub ? undefined : storiesById(found.rows));

  const sources = $derived(new Map(subs.value.map((s) => [s.id, nameOf(s)])));
  const feed = $derived(subs.value.find((s) => s.id === sub));
  const title = $derived(feed ? nameOf(feed) : (folder ?? 'Feed'));
  const edit = $derived(feed && isNewsletter(feed) ? 'Edit newsletter' : 'Edit feed');
  /** In a list of one feed, its name on every row says nothing. */
  const origin = (d: Document) => (sub ? (d.author ?? '') : (sources.get(d.subscription_id ?? '') ?? siteOf(d)));
  const unseen = $derived(found.rows.filter((d) => !d.seen).length);

  let list = $state<DocList>();
  let picking = $state.raw<DOMRect | null>(null);
  let editing = $state.raw<DOMRect | null>(null);
  const counts = live(() => !!picking, async (r, open) => (open ? unseenCounts(r.db) : null), null as Counts | null);
</script>

<ScreenHead {title} note={seen ? '' : unseen ? `${unseen} unseen` : ''}>
  <BulkActions {queue} rows={found.rows} {origin} />
  <FilterArticles {queue} />
  {#if feed}
    <button type="button" class="btn quiet small" aria-label={edit} title={edit} onclick={(e) => (editing = e.currentTarget.getBoundingClientRect())}><Icon name="settings" size={20} /><span class="word">{edit}</span></button>
  {/if}
  {#if unseen > 0}
    <button type="button" class="btn quiet small" aria-label="Mark all as seen" title="Mark all as seen (Shift+M)" onclick={() => list?.markAll()}><Icon name="checks" size={20} /><span class="word">Mark all as seen</span></button>
  {/if}
  {#snippet below()}
    <nav class="tabs" aria-label="Articles to show">
      <a href={hrefFor({ ...here, seen: undefined })} aria-current={seen ? undefined : 'page'}>Unseen</a>
      <a href={hrefFor({ ...here, seen: true })} aria-current={seen ? 'page' : undefined}>Seen</a>
      {#if layout.nav !== 'sidebar'}<button type="button" class="pick" aria-haspopup="dialog" onclick={(e) => (picking = e.currentTarget.getBoundingClientRect())}>{sub || folder ? 'Change feed' : 'All feeds'}<Icon name="down" size={16} /></button>{/if}
    </nav>
  {/snippet}
</ScreenHead>
<FilterSummary {queue} />
<Incoming count={found.incoming} />

{#if feed?.problem}<p class="problem">{isNewsletter(feed) ? 'The mailbox' : 'This feed'} has a problem: {feed.problem}</p>{/if}

{#if found.rows.length}
  <DocList bind:this={list} {queue} rows={found.rows} label={title} {origin} {stories} sources={sub ? undefined : sources} />
{:else if !app.status.ready}
  <p class="empty" role="status">Loading your library.</p>
{:else if found.ready && subs.ready && queue.filter}
  <p class="empty" role="status">No articles match these filters.</p>
{:else if found.ready && subs.ready}
  <div class="empty">
    {#if subs.value.length === 0}
      <p>You are not following any feeds yet. Add a site or a feed address, or import an OPML file from another reader. Newsletters come here too, once you <a class="inline" href="#/settings/newsletters">connect a mailbox</a>.</p>
      <p><a class="btn primary" href="#/settings/feeds">Add a feed</a></p>
    {:else if seen}
      <p>Nothing here yet. Articles you open or mark as seen come here.</p>
    {:else}
      <p>You have seen everything. {feed && isNewsletter(feed) ? 'The next mail from this sender comes here.' : 'Doppio checks for new articles about every 30 minutes.'}</p>
      <p><a class="btn" href={hrefFor({ ...here, seen: true })}>Show seen articles</a></p>
    {/if}
  </div>
{/if}

{#if picking}
  <Popup label="Choose a feed" from={picking} onclose={() => (picking = null)}>
    <div class="picker">
      <a class="option" href="#/feed" aria-current={sub || folder ? undefined : 'page'} onclick={() => (picking = null)}><Icon name="feed" size={20} />All feeds{#if counts.value?.feed}<span class="total num" aria-label="{counts.value.feed} unseen">{counts.value.feed}</span>{/if}</a>
      <FeedTree subs={subs.value} unseen={counts.value?.bySubscription ?? {}} current={here} onpick={() => (picking = null)} />
      <hr />
      <a class="option" href="#/settings/feeds" onclick={() => (picking = null)}><Icon name="settings" size={20} />Add and manage feeds</a>
    </div>
  </Popup>
{/if}
{#if editing && feed}
  <FeedEditor {feed} subs={subs.value} from={editing} onclose={() => (editing = null)} onunfollowed={() => go('#/feed', { replace: true })} />
{/if}

<style>
  .tabs { display: flex; align-items: stretch; gap: 0.2rem; }
  .tabs a { text-decoration: none; padding: 0 0.9rem; min-height: 2.5rem; display: inline-flex; align-items: center; color: var(--steel); font-weight: 560; border-bottom: 3px solid transparent; }
  .tabs a:first-child { margin-left: -0.9rem; }
  .tabs a[aria-current='page'] { color: var(--ink); border-bottom-color: var(--enamel); }
  .pick { margin-left: auto; display: inline-flex; align-items: center; gap: 0.3rem; padding: 0 0.4rem; font-weight: 560; font-size: 0.9rem; }
  .problem { margin: 0.8rem 1.1rem; }
  .empty { padding: 2.5rem 1.1rem; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .empty a:not(.inline) { text-decoration: none; justify-self: start; }
  .picker { --line: 2.75rem; --fold: 2.75rem; --pad: 0.8rem; }
  .picker .option { font-weight: 560; }
  .total { margin-left: auto; font-size: 0.82rem; color: var(--steel); font-weight: 450; }
</style>
