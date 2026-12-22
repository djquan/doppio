<script lang="ts">
  import type { Trouble } from '../replica/db.ts';

  let { trouble, over }: { trouble: Trouble; over: boolean } = $props();

  const says: Record<Trouble, [title: string, text: string]> = {
    blocked: ['Doppio is open in another tab', 'That tab runs an older version. Close it, and this one goes on by itself.'],
    slow: ['Opening your library takes long', 'Another Doppio tab may be holding it. Close the other tabs, or close the browser and open it again.'],
    newer: ['This page is older than your library', 'A newer Doppio has opened the library on this device. Reload to get that version. If this stays, the server went back to an older version and needs an update. Nothing was deleted.'],
    failed: ['Your library did not open', 'This browser did not let Doppio store anything. That happens in a private window, or when the device is full. Use a normal window or free some space, then try again.'],
    replaced: ['Doppio was updated in another tab', 'This tab no longer saves what you do. Copy anything you are typing, then reload.'],
    closed: ['The browser closed your library', 'This tab no longer saves what you do. Copy anything you are typing, then reload.'],
  };
</script>

<div class={['trouble', over && 'over']} role="alert">
  <h1>{says[trouble][0]}</h1>
  <p class="hint">{says[trouble][1]}</p>
  <button class="btn primary" type="button" onclick={() => location.reload()}>{over ? 'Reload' : 'Try again'}</button>
</div>

<style>
  .trouble { position: fixed; inset: 0; z-index: 70; display: grid; place-content: center; justify-items: center; gap: 0.8rem; padding: 1rem; text-align: center; background: var(--ground); color: var(--ink); }
  .trouble p { max-width: 32rem; }
  .over { inset: auto 0 0; background: var(--raise); border-top: 1px solid var(--steel); padding-bottom: calc(1rem + var(--safe-b)); }
</style>
