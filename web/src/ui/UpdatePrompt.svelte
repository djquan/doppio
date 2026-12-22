<script lang="ts">
  import { registerSW } from 'virtual:pwa-register';

  const HOUR = 3_600_000;

  let needRefresh = $state(false);
  const update = registerSW({
    immediate: true,
    onNeedRefresh: () => (needRefresh = true),
    // The browser looks for a new version only when a page loads, and an installed app can stay
    // open for weeks.
    onRegisteredSW: (_url, registration) => {
      setInterval(() => void registration?.update().catch(() => {}), HOUR);
    },
  });
</script>

{#if needRefresh}
  <div class="update" role="status">
    <span>A new version of Doppio is ready.</span>
    <button type="button" class="btn small primary" onclick={() => update(true)}>Reload</button>
    <button type="button" class="btn small quiet" onclick={() => (needRefresh = false)}>Later</button>
  </div>
{/if}

<style>
  .update { position: fixed; z-index: 55; top: calc(var(--safe-t) + 0.5rem); left: 50%; transform: translateX(-50%); display: flex; align-items: center; gap: 0.5rem; background: var(--raise); border: 1px solid var(--steel); padding: 0.4rem 0.5rem 0.4rem 1rem; border-radius: 0.6rem; box-shadow: 0 8px 24px rgb(0 0 0 / 0.2); width: max-content; max-width: calc(100vw - 1rem); }
</style>
