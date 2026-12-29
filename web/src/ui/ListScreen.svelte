<script lang="ts">
  import { openSave } from '../app/dialogs.ts';
  import { hrefFor, type Place } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { plural, siteOf } from '../lib/format.ts';
  import BulkActions from './BulkActions.svelte';
  import DocList from './DocList.svelte';
  import FilterArticles from './FilterArticles.svelte';
  import FilterSummary from './FilterSummary.svelte';
  import Incoming from './Incoming.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import { queueAt, queueRows } from './queue.svelte.ts';

  /** One screen shows one place for its whole life. */
  let { place }: { place: Place } = $props();

  const titles = { inbox: 'Inbox', later: 'Later', archive: 'Archive' } as const;
  // svelte-ignore state_referenced_locally
  const queue = queueAt(hrefFor({ name: 'list', place }), place);
  const all = () => true;
  const found = queueRows(() => queue, () => all);
  const unseen = $derived(found.rows.filter((d) => !d.seen).length);

  const empty = {
    inbox: 'Nothing in your inbox. Paste a link anywhere to save it, or follow a feed.',
    later: 'Nothing saved for later. Press L on an article, or swipe it to the right.',
    archive: 'Nothing archived yet. Press E on an article to archive it, or swipe it to the left.',
  } as const;
</script>

<ScreenHead title={titles[place]} note={unseen ? `${unseen} unseen` : found.rows.length ? plural(found.rows.length, 'item') : ''}>
  <BulkActions {queue} rows={found.rows} origin={siteOf} />
  <FilterArticles {queue} />
</ScreenHead>
<FilterSummary {queue} />
<Incoming count={found.incoming} />

{#if found.rows.length}
  <DocList {queue} rows={found.rows} label={titles[place]} origin={siteOf} />
{:else if !app.status.ready}
  <p class="empty" role="status">Loading your library.</p>
{:else if found.ready && queue.filter}
  <p class="empty" role="status">No articles match these filters.</p>
{:else if found.ready}
  <div class="empty">
    <p>{empty[place]}</p>
    {#if place === 'inbox'}
      <p class="acts">
        <button type="button" class="btn primary" onclick={() => openSave()}>Save a link or file</button>
        <a class="btn" href="#/settings/feeds">Add a feed</a>
      </p>
    {/if}
  </div>
{/if}

<style>
  .empty { padding: 2.5rem 1.1rem; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .acts { display: flex; gap: 0.6rem; flex-wrap: wrap; }
  .acts a { text-decoration: none; }
</style>
