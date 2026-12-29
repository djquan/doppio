<script lang="ts">
  import { onMount } from 'svelte';

  const HOUR = 3_600_000;
  let needRefresh = $state(false);
  let registration: ServiceWorkerRegistration | undefined;
  let reloading = false;

  onMount(() => {
    if (!import.meta.env.PROD || !('serviceWorker' in navigator)) return;
    const workers = navigator.serviceWorker;
    const events = new AbortController();
    const { signal } = events;
    let timer: ReturnType<typeof setInterval> | undefined;
    let controller = workers.controller;
    workers.addEventListener('controllerchange', () => {
      // Another tab can activate an update while this one has an unfinished edit.
      if (reloading) location.reload();
      else if (controller) needRefresh = true;
      controller = workers.controller;
    }, { signal });

    void workers.register('/sw.js').then((reg) => {
      if (signal.aborted) return;
      registration = reg;
      // Later dismisses just this version. A new worker can replace it while it waits.
      const watch = () => {
        const worker = reg.installing;
        worker?.addEventListener('statechange', () => {
          if (worker.state === 'installed' && reg.active && reg.waiting === worker) needRefresh = true;
        }, { signal });
      };
      reg.addEventListener('updatefound', watch, { signal });
      watch();
      if (reg.active && reg.waiting) needRefresh = true;
      // An installed reader can stay open for weeks without a navigation.
      timer = setInterval(() => void reg.update().catch(() => {}), HOUR);
    }).catch(() => {});
    return () => {
      events.abort();
      clearInterval(timer);
    };
  });

  function reload() {
    const waiting = registration?.waiting;
    if (!waiting) return location.reload();
    reloading = true;
    waiting.postMessage({ type: 'SKIP_WAITING' });
  }
</script>

{#if needRefresh}
  <div class="update" role="status">
    <span>A new version of Doppio is ready.</span>
    <button type="button" class="btn small primary" onclick={reload}>Reload</button>
    <button type="button" class="btn small quiet" onclick={() => (needRefresh = false)}>Later</button>
  </div>
{/if}

<style>
  .update { position: fixed; z-index: 75; top: calc(var(--safe-t) + 0.5rem); left: 50%; transform: translateX(-50%); display: flex; align-items: center; gap: 0.5rem; background: var(--raise); border: 1px solid var(--steel); padding: 0.4rem 0.5rem 0.4rem 1rem; border-radius: 0.6rem; box-shadow: 0 8px 24px rgb(0 0 0 / 0.2); width: max-content; max-width: calc(100vw - 1rem); }
</style>
