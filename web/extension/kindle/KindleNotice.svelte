<script lang="ts">
  import { onMount } from 'svelte';
  import type { Connection } from '../connection.ts';
  import { kindleState } from './state.ts';

  /** Shorter trouble passes by itself, or with the next visit to the notebook. */
  const LONG = 7 * 24 * 60 * 60 * 1000;

  let { to }: { to: Connection } = $props();
  let stuck = $state(false);

  onMount(async () => {
    const state = await kindleState(to);
    stuck = !!state?.last?.stop && Date.now() - (state.syncedAt ?? state.connectedAt) > LONG;
  });
</script>

{#if stuck}
  <p class="hint">Kindle has not synced for a week. <button type="button" onclick={() => chrome.runtime.openOptionsPage()}>See why</button></p>
{/if}

<style>
  button { text-decoration: underline; text-underline-offset: 0.18em; }
</style>
