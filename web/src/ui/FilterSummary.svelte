<script lang="ts">
  import { describeFilter } from '../lib/filters.ts';
  import type { Queue } from './queue.svelte.ts';
  let { queue }: { queue: Queue } = $props();
</script>

{#if queue.filter}
  <div class="summary">
    <span>{describeFilter(queue.filter)}</span>
    <button type="button" class="btn quiet small" onclick={() => queue.filterBy(null)}>Clear filters</button>
  </div>
{/if}

<style>
  .summary { display: flex; align-items: center; justify-content: space-between; gap: 0.5rem; background: var(--enamel-soft); padding: 0.25rem 0.55rem 0.25rem 1.1rem; color: var(--enamel); }
  span { font-size: 0.88rem; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  button { flex: none; }
</style>
