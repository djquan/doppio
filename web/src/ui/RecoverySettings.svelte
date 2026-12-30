<script lang="ts">
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { download } from '../lib/download.ts';
  import { plural } from '../lib/format.ts';
  import { keepRecovered, readRecoveryFile, type RecoveryFile } from '../replica/recovery.ts';
  import type { Replica } from '../replica/replica.ts';

  let { replica, keys }: { replica: Replica; keys: number[] } = $props();
  let picker: HTMLInputElement;
  let clearing = $state.raw<number[]>();
  let preview = $state.raw<RecoveryFile>();
  let busy = $state(false);
  let problem = $state('');
  let status = $state('');

  const current = () => replica.open && app.replica === replica;

  async function choose() {
    const file = picker.files?.[0];
    picker.value = '';
    if (!file || !current()) return;
    busy = true;
    status = problem = '';
    const result = await readRecoveryFile(file);
    busy = false;
    if (!current()) return;
    if ('problem' in result) problem = result.problem;
    else preview = result;
  }

  async function keep() {
    if (!preview || busy || !current()) return;
    busy = true;
    problem = '';
    try {
      const added = await keepRecovered(replica.db, preview.copies);
      if (!current()) return;
      if (added) replica.bus.emit(['recovered']);
      status = added ? `Added ${plural(added, 'local copy', 'local copies')}.` : 'These copies are already on this device.';
      preview = undefined;
    } catch {
      problem = 'Could not store the highlights. Check the free space on this device and try again.';
    } finally {
      busy = false;
    }
  }

  async function downloadRecovered() {
    try {
      const rows = await replica.db.getAll('recovered');
      if (!rows.length || !current()) return;
      download(new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json' }), 'doppio-recovered-highlights.json');
    } catch {
      if (current()) toast('Could not download your highlights. The copies are still here.');
    }
  }

  async function clearRecovered() {
    if (!clearing || busy || !current()) return;
    busy = true;
    try {
      const tx = replica.db.transaction('recovered', 'readwrite');
      await Promise.all([tx.done, ...clearing.map((key) => tx.store.delete(key))]);
      if (!current()) return;
      replica.bus.emit(['recovered']);
      status = clearing.length === 1 ? 'Local copy cleared.' : 'Local copies cleared.';
      clearing = undefined;
    } catch {
      if (current()) toast('Could not clear the recovered highlights.');
    } finally {
      busy = false;
    }
  }
</script>

<section>
  <h2>Recovered highlights</h2>
  {#if keys.length}
    <p>You have {plural(keys.length, 'local copy', 'local copies')} on this device. Open an article and choose <strong>More actions &gt; Recovered highlights</strong> to restore a passage. Upload the file again first if it’s missing.</p>
    <p>Download a private JSON copy before signing out. Check that restored highlights have synced before clearing these copies.</p>
  {:else}
    <p class="hint">Import recovered highlights or pending changes downloaded from the Chrome extension as JSON.</p>
  {/if}
  <input hidden type="file" accept=".json,application/json" aria-label="Recovery file" bind:this={picker} onchange={choose} />
  {#if preview}
    <div role="status">
      <p>{plural(preview.copies.length, 'highlight')} for <strong>{app.user?.username}</strong> on this device. Duplicates will be skipped. Nothing goes to the server until you restore a passage to an article.</p>
      {#if preview.fromExtension}
        <p>Pending deletions are skipped. Chrome may still send your changes. Check the article before restoring a copy.</p>
      {/if}
      {#each preview.copies.slice(0, 3) as copy}
        <p class="sample"><strong>{copy.title || 'Untitled'}</strong><br />{copy.quote}</p>
      {/each}
      {#if preview.copies.length > 3}<p class="hint">And {preview.copies.length - 3} more.</p>{/if}
    </div>
    <p class="row">
      <button class="btn primary" type="button" disabled={busy} onclick={keep}>Keep on this device</button>
      <button class="btn quiet" type="button" disabled={busy} onclick={() => { preview = undefined; problem = ''; }}>Cancel import</button>
    </p>
  {:else if clearing}
    <p class="problem">Delete {clearing.length === 1 ? 'this local copy' : `these ${clearing.length} local copies`}? This cannot be undone.</p>
    <p class="row">
      <button class="btn" type="button" disabled={busy} onclick={clearRecovered}>Delete local copies</button>
      <button class="btn quiet" type="button" disabled={busy} onclick={() => (clearing = undefined)}>Keep highlights</button>
    </p>
  {:else}
    <p class="row">
      {#if keys.length}
        <button class="btn" type="button" onclick={downloadRecovered}>Download recovered highlights</button>
      {/if}
      <button class="btn" type="button" disabled={busy} onclick={() => picker.click()}>Import recovered highlights</button>
      {#if keys.length}
        <button class="btn quiet" type="button" disabled={busy} onclick={() => { status = problem = ''; clearing = keys; }}>Clear recovered highlights</button>
      {/if}
    </p>
  {/if}
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  {#if status}<p role="status">{status}</p>{/if}
</section>

<style>
  .sample { display: -webkit-box; line-clamp: 3; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
</style>
