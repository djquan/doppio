<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { dismiss, toasts } from '../app/toasts.ts';
  import { app } from '../app/state.svelte.ts';

  const list = fromStore(toasts);
  let dismissed = $state(false);
  $effect(() => {
    if (!app.engine || !app.status.storageFull) dismissed = false;
  });
</script>

<div class="toasts" role="status" aria-live="polite">
  {#if app.engine && app.status.storageFull && !app.signedOut && !dismissed}
    <div class="toast">
      <span>Free up space on this device to resume sync.</span>
      <button type="button" class="btn quiet small" onclick={() => (dismissed = true)}>Dismiss</button>
    </div>
  {/if}
  {#each list.current as t (t.id)}
    <div class="toast">
      <span>{t.text}</span>
      {#if t.action}
        <button type="button" class="btn quiet small" onclick={() => { t.action?.run(); dismiss(t.id); }}>{t.action.label}</button>
      {/if}
    </div>
  {/each}
</div>

<style>
  .toasts { position: fixed; z-index: 50; left: 0; right: 0; bottom: calc(max(var(--nav-h), var(--dock-h)) + var(--safe-b) + 0.6rem); display: grid; justify-items: center; gap: 0.4rem; pointer-events: none; padding-inline: 0.6rem; }
  .toast { pointer-events: auto; display: flex; align-items: center; gap: 0.6rem; max-width: 30rem; background: var(--ink); color: var(--ground); padding: 0.35rem 0.4rem 0.35rem 1rem; border-radius: 0.6rem; box-shadow: 0 8px 24px rgb(0 0 0 / 0.25); font-size: 0.95rem; animation: rise 0.18s ease-out; }
  .toast :global(.btn) { color: inherit; text-decoration: underline; font-weight: 650; }
  .toast :global(.btn:hover) { background: rgb(255 255 255 / 0.12); }
  @keyframes rise { from { transform: translateY(8px); opacity: 0; } }
  :global(:root:is([data-nav='rail'], [data-nav='sidebar'])) .toasts { left: var(--nav-w); justify-items: start; padding-inline: 1rem; }
</style>
