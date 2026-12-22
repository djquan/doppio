<script lang="ts">
  import type { Document } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { openSave } from '../app/dialogs.ts';
  import { plural } from '../lib/format.ts';
  import { listByLocation } from '../replica/queries.ts';
  import DocRow from './DocRow.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import { frozenDocs } from './frozenDocs.svelte.ts';
  import { listFocus } from './listFocus.svelte.ts';

  let { place }: { place: 'inbox' | 'later' | 'archive' } = $props();

  const titles = { inbox: 'Inbox', later: 'Later', archive: 'Archive' } as const;
  // svelte-ignore state_referenced_locally
  const members = live(() => place, (r, p) => listByLocation(r.db, p), [] as Document[]);
  const frozen = frozenDocs(members, () => place);
  const rows = $derived(frozen.rows);
  const unseenHere = $derived(rows.filter((d) => d.location === place && !d.seen).length);

  const live_rows = $derived(rows.filter((d) => d.location === place));
  // svelte-ignore state_referenced_locally
  const keys = listFocus(place, () => live_rows, () => rows);

  const empty = {
    inbox: 'Nothing in your inbox. Paste a link anywhere to save it, or follow a feed in Settings.',
    later: 'Nothing saved for later. Press L on an article, or use the clock button on a row.',
    archive: 'Nothing archived yet. Press E on an article to archive it.',
  } as const;
</script>

<ScreenHead title={titles[place]} note={rows.length ? (unseenHere ? `${unseenHere} unread` : plural(live_rows.length, 'item')) : ''} />

{#if frozen.incoming > 0}
  <button type="button" class="incoming" onclick={() => frozen.refresh()}>{plural(frozen.incoming, 'new item')}. Show</button>
{/if}

{#if rows.length}
  <ul class="list" aria-label={titles[place]}>
    {#each rows as doc (doc.id)}
      <DocRow
        {doc}
        {place}
        focused={doc.id === keys.focusedId}
        onmove={(id, to) => keys.relocate(id, to)}
        onundo={(id) => void app.mutations?.moveDocument(id, place)}
        onfocus={(id) => keys.focus(id)}
      />
    {/each}
  </ul>
{:else if members.ready}
  {#if !app.status.ready}
    <p class="empty" role="status">Loading your library.</p>
  {:else}
    <div class="empty">
      <p>{empty[place]}</p>
      {#if place === 'inbox'}
        <p class="acts">
          <button type="button" class="btn primary" onclick={() => openSave()}>Save a link</button>
          <a class="btn" href="#/settings/feeds">Add a feed</a>
        </p>
      {/if}
    </div>
  {/if}
{/if}

<style>
  .list { max-width: 64rem; }
  .empty { padding: 2.5rem 1.1rem; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .acts { display: flex; gap: 0.6rem; flex-wrap: wrap; }
  .acts a { text-decoration: none; }
  .incoming { display: block; width: 100%; padding: 0.6rem 1.1rem; text-align: left; background: var(--enamel); color: var(--on-enamel); font-weight: 600; min-height: 2.75rem; }
</style>
