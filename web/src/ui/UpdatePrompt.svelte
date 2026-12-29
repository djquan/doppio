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
    let timer: ReturnType<typeof setTimeout> | undefined;
    let delay = 2000;
    let checking = false;
    let controller = workers.controller;
    workers.addEventListener('controllerchange', () => {
      // Another tab can activate an update while this one has an unfinished edit.
      if (reloading) location.reload();
      else if (controller) needRefresh = true;
      controller = workers.controller;
    }, { signal });

    // The first install can fail after register resolves, while caching the app.
    // A discarded registration needs a new register call, even if the tab stays open.
    async function install() {
      if (checking || registration?.active) return;
      checking = true;
      clearTimeout(timer);
      try {
        if (!registration?.installing && !registration?.waiting) watch(await workers.register('/sw.js'));
      } catch {
        // Retry on the next check or when the network returns.
      } finally {
        checking = false;
        if (!signal.aborted && !registration?.active) {
          timer = setTimeout(install, delay);
          delay = Math.min(delay * 2, HOUR);
        }
      }
    }

    function watch(reg: ServiceWorkerRegistration) {
      if (signal.aborted) return;
      if (registration === reg) return;
      registration = reg;
      // Later dismisses just this version. A new worker can replace it while it waits.
      const found = () => {
        const worker = reg.installing;
        worker?.addEventListener('statechange', () => {
          if (worker.state === 'installed' && reg.active && reg.waiting === worker) needRefresh = true;
        }, { signal });
      };
      reg.addEventListener('updatefound', found, { signal });
      found();
      if (reg.active && reg.waiting) needRefresh = true;
    }
    window.addEventListener('online', install, { signal });
    void install();
    const hourly = setInterval(() => {
      if (registration?.active) void registration.update().catch(() => {});
    }, HOUR);
    return () => {
      events.abort();
      clearTimeout(timer);
      clearInterval(hourly);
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
