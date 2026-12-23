<script lang="ts">
  import { plural } from '../lib/format.ts';
  import { refreshList } from './queue.svelte.ts';

  let { count }: { count: number } = $props();
</script>

{#if count > 0}
  <button type="button" onclick={refreshList}>{plural(count, 'new item')}. Show</button>
{/if}

<style>
  button { display: block; width: 100%; padding: 0.6rem 1.1rem; text-align: left; background: var(--enamel); color: var(--on-enamel); font-weight: 600; min-height: 2.75rem; }
</style>
