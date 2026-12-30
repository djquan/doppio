<script lang="ts">
  import type { Document } from '../api/types.ts';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';
  import type { Queue } from './queue.svelte.ts';

  let { rows, queue, origin }: { rows: Document[]; queue: Queue; origin: (doc: Document) => string } = $props();
  let open = $state<'select' | 'filter' | null>(null);
  let busy = $state(false);
  function close() {
    open = null;
  }
</script>

{#if rows.length}
  <button type="button" class="btn quiet small" aria-label="Select articles" aria-haspopup="dialog" title="Select articles" disabled={busy} onclick={() => (open = 'select')}>
    <Icon name="select" size={20} /><span class="word">Select</span>
  </button>
{/if}
<button type="button" class="btn quiet small" aria-label="Filter articles" aria-pressed={!!queue.filter} title="Filter articles" aria-haspopup="dialog" disabled={busy} onclick={() => (open = 'filter')}>
  <Icon name="filter" size={20} /><span class="word">Filter</span>
</button>

{#snippet unavailable()}
  <p role="alert">Could not load this tool. Reconnect and reload the app.</p>
  <button type="button" class="btn" onclick={close}>Close</button>
{/snippet}

{#if open === 'select'}
  <Popup label="Select articles" width={496} onclose={close}>
    {#await import('./BulkActions.svelte')}
      <p role="status">Loading selection…</p>
    {:then form}
      <form.default {queue} {rows} {origin} bind:busy onclose={close} />
    {:catch}
      {@render unavailable()}
    {/await}
  </Popup>
{:else if open === 'filter'}
  <Popup label="Filter articles" width={440} onclose={close}>
    {#await import('./FilterArticles.svelte')}
      <p role="status">Loading filters…</p>
    {:then form}
      <form.default {queue} bind:busy onclose={close} />
    {:catch}
      {@render unavailable()}
    {/await}
  </Popup>
{/if}

<style>
  button[aria-pressed=true] { background: var(--enamel-soft); color: var(--enamel); }
</style>
