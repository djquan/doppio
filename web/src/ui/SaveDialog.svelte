<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { closeSave, saveDialog } from '../app/dialogs.ts';
  import { toast } from '../app/toasts.ts';
  import type { Location } from '../api/types.ts';
  import { pageAddress } from '../lib/limits.ts';
  import { change } from './change.ts';
  import { addSaved, showSaved } from './queue.svelte.ts';

  const dlg = fromStore(saveDialog);
  let dialog = $state<HTMLDialogElement>();
  let url = $state('');
  let problem = $state('');
  let input = $state<HTMLInputElement>();

  /** The title that came with a shared address, unless the address was changed since. */
  const title = $derived(url === dlg.current.url ? dlg.current.title : undefined);

  $effect(() => {
    if (dlg.current.open && !dialog?.open) {
      url = dlg.current.url;
      problem = dlg.current.shared && !url ? 'There was no web address in what you shared.' : '';
      dialog?.showModal();
      queueMicrotask(() => input?.select());
    }
    if (!dlg.current.open && dialog?.open) dialog.close();
  });

  async function save(e: SubmitEvent | Event, location: Location = 'inbox') {
    e.preventDefault();
    const address = pageAddress(url);
    let id = '';
    let seen = false;
    problem = 'problem' in address ? address.problem : await change(async (m) => {
      id = await m.saveUrl(address.href, { location, title });
      seen = addSaved(id, location);
    });
    if (problem) return;
    closeSave();
    toast(location === 'later' ? 'Saved for later.' : 'Saved to your inbox.', seen ? undefined : { label: 'Show', run: () => showSaved(id, location) });
  }
</script>

<dialog bind:this={dialog} onclose={closeSave} aria-labelledby="save-title">
  <form onsubmit={save} novalidate>
    <h2 id="save-title">Save a link</h2>
    {#if title}<p>{title}</p>{/if}
    <label class="field">
      <span>Web address</span>
      <input class="input" type="url" inputmode="url" placeholder="https://" bind:value={url} bind:this={input} autocomplete="off" autocapitalize="off" spellcheck="false" />
    </label>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <p class="hint">The page is fetched and cleaned up in the background. It shows up in your list straight away.</p>
    <div class="row">
      <button type="submit" class="btn primary">Save to inbox</button>
      <button type="button" class="btn" onclick={(e) => save(e, 'later')}>Save for later</button>
      <button type="button" class="btn quiet" onclick={closeSave}>Cancel</button>
    </div>
  </form>
</dialog>

<style>
  dialog { border: 1px solid var(--rule); border-radius: 0.8rem; background: var(--surface); color: var(--ink); width: min(30rem, calc(100vw - 1.5rem)); padding: 1.2rem 1.3rem; }
  dialog::backdrop { background: var(--scrim); }
  form { display: grid; gap: 0.9rem; }
  h2 { font-size: 1.25rem; }
  .row { display: flex; gap: 0.5rem; }
  @media (max-width: 30rem) {
    .row { display: grid; grid-template-columns: 1fr 1fr; }
    .row .btn { padding: 0.3rem 0.4rem; }
    .row .quiet { grid-column: 1 / -1; }
  }
</style>
