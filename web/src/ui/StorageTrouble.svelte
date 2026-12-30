<script lang="ts">
  import { startOver, type ResetWarning } from '../app/session.svelte.ts';
  import { plural } from '../lib/format.ts';
  import type { Trouble } from '../replica/db.ts';

  let { trouble, over }: { trouble: Trouble; over: boolean } = $props();

  const says: Record<Trouble, [title: string, text: string]> = {
    blocked: ['Doppio is open in another tab', 'That tab runs an older version. Close it, and this one goes on by itself.'],
    slow: ['Opening your library takes long', 'Another Doppio tab may be holding it. Close the other tabs, or close the browser and open it again.'],
    newer: ['This page is older than your library', 'A newer Doppio has opened the library on this device, and this version cannot read it. Nothing was deleted. When the newer version is there, it is offered at the top of this page.'],
    failed: ['Your library did not open', 'This browser did not let Doppio store anything. That happens in a private window, or when the device is full. Use a normal window or free some space, then try again.'],
    replaced: ['Doppio was updated in another tab', 'This tab no longer saves what you do. Copy anything you are typing, then reload.'],
    closed: ['The browser closed your library', 'This tab no longer saves what you do. Copy anything you are typing, then reload.'],
  };

  let warning = $state.raw<ResetWarning>();
  let checking = $state(false);
  let problem = $state('');

  async function checkCopy() {
    if (checking) return;
    checking = true;
    problem = '';
    try {
      const current = await startOver(warning);
      if (warning && current) problem = 'The local copy changed. Check the warning again.';
      warning = current;
    } catch {
      warning = undefined;
      problem = 'Could not check this copy. Close other Doppio tabs and try again.';
    } finally {
      checking = false;
    }
  }
</script>

<div class={['trouble', over && 'over']} role="alert">
  <h1>{says[trouble][0]}</h1>
  <p class="hint">{says[trouble][1]}</p>
  <button class="btn primary" type="button" onclick={() => location.reload()}>{over ? 'Reload' : 'Try again'}</button>
  {#if trouble === 'newer'}
    {#if problem}<p class="problem">{problem}</p>{/if}
    {#if !warning}
      <button class="btn quiet" type="button" disabled={checking} onclick={checkCopy}>Use this version instead</button>
    {:else}
      <p class="hint">
        This deletes the copy on this device and downloads your library from the server again.
        {warning.count > 0 ? `${plural(warning.count, 'change')} made here never reached the server and will be lost.` : 'Everything made here has reached the server.'}
      </p>
      <button class="btn" type="button" disabled={checking} onclick={checkCopy}>Delete this copy and download again</button>
    {/if}
  {/if}
</div>

<style>
  .trouble { position: fixed; inset: 0; z-index: 70; display: grid; place-content: center; justify-items: center; gap: 0.8rem; padding: 1rem; text-align: center; background: var(--ground); color: var(--ink); }
  .trouble p { max-width: 32rem; }
  .over { inset: auto 0 0; background: var(--raise); border-top: 1px solid var(--steel); padding-bottom: calc(1rem + var(--safe-b)); }
</style>
