<script lang="ts">
  import { onMount } from 'svelte';
  import { reloadForUpdate } from '../app/stale.ts';

  onMount(() => void reloadForUpdate());
</script>

<div class="missing" role="alert">
  <h1>This screen did not load</h1>
  <p class="hint">Doppio was updated, or the connection dropped. Reload to get the current version.</p>
  <button class="btn primary" type="button" onclick={() => location.reload()}>Reload</button>
</div>

<style>
  .missing { min-height: 70dvh; display: grid; place-content: center; justify-items: center; gap: 0.8rem; padding: 1rem; text-align: center; }
</style>
