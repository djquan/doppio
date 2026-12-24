<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { tick } from 'svelte';
  import { deleteDialog } from '../app/dialogs.ts';
  import Popup from './Popup.svelte';

  const asked = fromStore(deleteDialog);
  const marks = $derived(asked.current?.highlights ?? 0);

  /** Close first, so focus is back on the page before what had it is gone. */
  function confirm() {
    const { run } = asked.current!;
    deleteDialog.set(null);
    void tick().then(run);
  }
</script>

{#if asked.current}
  <Popup label={asked.current.fromKindle ? 'Delete book' : 'Delete article'} width={340} onclose={() => deleteDialog.set(null)}>
    <div class="ask">
      <h2>Delete “{asked.current.title}”?</h2>
      <p class="hint">{marks ? `${marks === 1 ? 'The highlight you made in it goes' : `The ${marks} highlights you made in it go`} too. ` : ''}This cannot be undone{asked.current.fromKindle ? ', and the book will not come again from Kindle' : ''}.</p>
      <div class="row">
        <button type="button" class="btn primary" onclick={confirm}>Delete</button>
        <button type="button" class="btn quiet" onclick={() => deleteDialog.set(null)}>Cancel</button>
      </div>
    </div>
  </Popup>
{/if}

<style>
  .ask { display: grid; gap: 0.8rem; padding: 0.6rem; }
  h2 { font-size: 1.05rem; line-height: 1.35; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .row { display: flex; gap: 0.4rem; }
</style>
