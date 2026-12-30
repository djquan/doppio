<script lang="ts">
  import { COLORS } from '../api/types.ts';
  import { go, hrefFor } from '../app/router.ts';
  import { dates } from '../lib/filters.ts';
  import { describeHighlights, type HighlightFilter } from '../lib/highlight-filters.ts';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';

  let { filter }: { filter: HighlightFilter } = $props();
  let draft = $state<HighlightFilter>();
  function apply(e: SubmitEvent) {
    e.preventDefault();
    if (!draft) return;
    go(hrefFor({ name: 'highlights', tag: filter.tag, words: draft.words?.trim(),
      publication: draft.publication?.trim(), date: draft.date, color: draft.color }));
    draft = undefined;
  }
</script>

<button type="button" class="btn quiet small" aria-haspopup="dialog" aria-label="Filter highlights"
  title="Filter highlights" aria-pressed={!!describeHighlights(filter)} onclick={() => (draft = { ...filter })}>
  <Icon name="filter" size={20} /><span class="word">Filter</span>
</button>

{#if draft}
  <Popup label="Filter highlights" width={420} onclose={() => (draft = undefined)}>
    <form onsubmit={apply}>
      <h2>Filter highlights</h2>
      {#if filter.tag}<p class="hint">Tagged {filter.tag}</p>{/if}
      <label class="field">Words in passage, note or tags<input type="search" class="input" bind:value={draft.words} /></label>
      <label class="field">Publication or author<input class="input" bind:value={draft.publication} /></label>
      <label class="field">Color<select class="input" bind:value={draft.color}>
        <option value={undefined}>Any color</option>
        {#each COLORS as color}<option value={color}>{color[0]?.toUpperCase()}{color.slice(1)}</option>{/each}
      </select></label>
      <label class="field">Highlighted<select class="input" bind:value={draft.date}>
        {#each Object.entries(dates) as [value, label]}<option value={value || undefined}>{label}</option>{/each}
      </select></label>
      <div>
        <button class="btn quiet" type="button" onclick={() => (draft = {})}>Reset</button>
        <button class="btn primary" type="submit">Apply filters</button>
      </div>
    </form>
  </Popup>
{/if}

<style>
  button[aria-pressed=true] { background: var(--enamel-soft); color: var(--enamel); }
  form { display: grid; gap: 0.7rem; padding: 0.55rem; grid-template-columns: minmax(0, 1fr); }
  form div { display: flex; gap: 0.5rem; justify-content: space-between; flex-wrap: wrap; }
  h2 { font-size: 1.1rem; }
</style>
