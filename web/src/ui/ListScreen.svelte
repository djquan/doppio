<script lang="ts">
  import { onMount } from 'svelte';
  import type { Document, Location } from '../api/types.ts';
  import { go } from '../app/router.ts';
  import { live } from '../app/live.svelte.ts';
  import { offer, recallFocus, rememberFocus } from '../app/keyctx.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { openSave } from '../app/dialogs.ts';
  import { plural } from '../lib/format.ts';
  import { listByLocation } from '../replica/queries.ts';
  import { fromStore } from 'svelte/store';
  import DocRow from './DocRow.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import { frozenDocs } from './frozenDocs.svelte.ts';

  let { place }: { place: 'inbox' | 'later' | 'archive' } = $props();

  const titles = { inbox: 'Inbox', later: 'Later', archive: 'Archive' } as const;
  const members = live(() => place, (r, p) => listByLocation(r.db, p), [] as Document[]);
  const frozen = frozenDocs(members, () => place);
  const rows = $derived(frozen.rows);
  const unseenHere = $derived(rows.filter((d) => d.location === place && !d.seen).length);
  const sync = $derived(app.engine ? fromStore(app.engine.status) : null);

  let focusedId = $state<string | null>(recallFocus(place) ?? null);
  const live_rows = $derived(rows.filter((d) => d.location === place));
  $effect(() => {
    if (focusedId && !rows.some((d) => d.id === focusedId)) focusedId = null;
  });

  function move(delta: 1 | -1) {
    const ids = live_rows.map((d) => d.id);
    if (!ids.length) return;
    const i = focusedId ? ids.indexOf(focusedId) : -1;
    const next = ids[Math.min(ids.length - 1, Math.max(0, i + delta))]!;
    focusedId = next;
    rememberFocus(place, next);
    queueMicrotask(() => document.querySelector(`[data-id="${next}"]`)?.scrollIntoView({ block: 'nearest' }));
  }

  function relocate(id: string, to: Location) {
    const doc = rows.find((d) => d.id === id);
    if (!doc || !app.mutations) return;
    const from = doc.location;
    void app.mutations.moveDocument(id, to);
    const said = { archive: 'Archived', later: 'Saved for later', inbox: 'Moved to inbox', feed: 'Moved' }[to];
    toast(`${said}.`, { label: 'Undo', run: () => void app.mutations?.moveDocument(id, from) });
  }

  onMount(() =>
    offer({
      list: {
        move,
        open() {
          if (focusedId) go(`#/read/${focusedId}`);
        },
        move_to(to) {
          if (focusedId && to !== place) {
            const ids = live_rows.map((d) => d.id);
            const i = ids.indexOf(focusedId);
            relocate(focusedId, to);
            focusedId = ids[i + 1] ?? ids[i - 1] ?? null;
          }
        },
        toggleSeen() {
          const d = rows.find((x) => x.id === focusedId);
          if (d) void app.mutations?.setSeen([d.id], !d.seen);
        },
      },
    }),
  );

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
        focused={doc.id === focusedId}
        onmove={relocate}
        onundo={(id) => void app.mutations?.moveDocument(id, place)}
        onfocus={(id) => ((focusedId = id), rememberFocus(place, id))}
      />
    {/each}
  </ul>
{:else if members.ready}
  {#if !sync?.current.ready}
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
