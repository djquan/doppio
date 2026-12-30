<script lang="ts">
  import { onDestroy } from 'svelte';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { download } from '../lib/download.ts';
  import { exportHighlights, type HighlightGroup } from '../lib/exportHighlights.ts';
  import { plural } from '../lib/format.ts';
  import type { Db } from '../replica/db.ts';
  import Popup from './Popup.svelte';

  let { from, count, title, tag, summary, read, onclose }: {
    from: DOMRect;
    count: number;
    title?: string;
    tag?: string;
    summary?: string;
    read: (db: Db) => Promise<HighlightGroup[]>;
    onclose: () => void;
  } = $props();

  const owner = app.replica;
  let links = $state(false);
  let saving = $state(false);
  let closed = false;
  onDestroy(() => { closed = true; });

  async function save(format: 'md' | 'json') {
    if (saving || !owner?.open || owner !== app.replica) return;
    saving = true;
    try {
      const groups = await read(owner.db);
      if (closed || owner !== app.replica || !owner.open) return;
      if (groups.some((g) => g.items.length)) {
        download(exportHighlights(groups, format, links), `doppio-highlights.${format}`);
      } else toast('There are no highlights left to export.');
      onclose();
    } catch {
      if (!closed && owner === app.replica) toast(title ? 'Could not download the highlights. Try again.' : 'Could not download the highlights. Try a smaller set by choosing a tag.');
    } finally {
      saving = false;
    }
  }
</script>

<Popup label="Export highlights" {from} width={338} {onclose}>
  <div class="export">
    <h2>Export {plural(count, 'highlight')}</h2>
    {#if title}<p><strong>{title}</strong></p>{/if}
    {#if summary}<p class="hint">{summary}</p>{/if}
    {#if tag}<p>Tagged <strong>{tag}</strong></p>{/if}
    <p class="hint">Includes notes and tags on this device. Keep the file private.</p>
    <label><input type="checkbox" bind:checked={links} disabled={saving} />Include original links</label>
    {#if links}<p class="hint">Some links may give access to private pages.</p>{/if}
    <div class="formats">
      <button type="button" class="btn primary" disabled={saving} onclick={() => save('md')}>Markdown</button>
      <button type="button" class="btn" disabled={saving} onclick={() => save('json')}>JSON</button>
    </div>
    {#if saving}<p role="status">Preparing highlights…</p>{/if}
  </div>
</Popup>

<style>
  .export { display: grid; gap: 0.6rem; padding: 0.7rem; }
  .export label, .formats { display: flex; align-items: center; gap: 0.6rem; min-height: 2.75rem; flex-wrap: wrap; }
  .formats button { flex: 1; }
  .export p { overflow-wrap: anywhere; }
</style>
