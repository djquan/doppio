<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import type { Document } from '../api/types.ts';
  import { tagIn } from '../lib/tags.ts';
  import type { SelectionEdit } from '../sync/mutations.ts';
  import Icon from './Icon.svelte';
  import type { Queue } from './queue.svelte.ts';
  import { editArticles, markArticles, pinArticles } from './triage.ts';

  let { rows, queue, origin, busy = $bindable(), onclose }: { busy: boolean; onclose: () => void; rows: Document[]; queue: Queue; origin: (doc: Document) => string } = $props();

  const page = 50;
  const picked = new SvelteSet<string>();
  let limit = $state(page);
  let tag = $state<string | null>(null);
  let problem = $state('');
  const shown = $derived(rows.slice(0, limit));
  const selected = $derived(shown.filter((d) => picked.has(d.id)));
  const all = $derived(shown.length === selected.length);
  const seen = $derived(selected.some((d) => !d.seen));

  async function apply(edit: SelectionEdit | 'seen' | 'pin') {
    if (!selected.length || busy) return;
    busy = true;
    try {
      if (edit === 'seen') {
        if (await markArticles(selected, seen, queue)) onclose();
        else problem = 'Could not store this change. Try again.';
      } else {
        problem = edit === 'pin' ? await pinArticles(selected) : await editArticles(selected, edit);
        if (!problem) onclose();
      }
    } finally {
      busy = false;
    }
  }
</script>

<div class="selection">
  <div class="line">
    <h2 aria-live="polite">{selected.length} selected</h2>
    <button type="button" class="btn quiet small" disabled={busy || !shown.length} {@attach (el) => el.focus()} onclick={() => {
      if (all) picked.clear();
      else for (const d of shown) picked.add(d.id);
    }}>{all ? 'Clear selection' : shown.length === rows.length ? 'Select all' : `Select first ${shown.length}`}</button>
    <button type="button" class="btn quiet small" aria-label="Close selection" onclick={onclose}><Icon name="close" size={18} /></button>
  </div>
  <div class="choices">
    {#each shown as d (d.id)}
      <label>
        <input type="checkbox" disabled={busy} checked={picked.has(d.id)} onchange={(e) => {
          if (e.currentTarget.checked) picked.add(d.id);
          else picked.delete(d.id);
          problem = '';
        }} />
        <span>{d.title || 'Untitled article'}<small>{origin(d)}</small></span>
      </label>
    {:else}
      <p class="hint">No articles left in this list.</p>
    {/each}
    {#if shown.length < rows.length}
      <button type="button" class="btn quiet" onclick={() => (limit += page)}>Show more articles</button>
    {/if}
  </div>
  {#if problem}<p class="hint" role="alert">{problem}</p>{/if}
  {#if tag !== null}
    <form class="line" onsubmit={(e) => {
      e.preventDefault();
      const value = tagIn(tag ?? '');
      if (value) void apply({ type: 'addTag', tag: value });
    }}>
      <input class="input" aria-label="Tag" placeholder="Add a tag" bind:value={tag} disabled={busy} oninput={() => (problem = '')} {@attach (el) => el.focus()} />
      <button type="submit" class="btn primary small" disabled={busy || !tag.trim() || !selected.length}>Apply tag</button>
      <button type="button" class="btn quiet small" disabled={busy} onclick={() => { tag = null; problem = ''; }}>Back</button>
    </form>
  {:else}
    <div class="line actions">
      {#if queue.place !== 'archive'}
        <button type="button" class="btn small" disabled={busy || !selected.length} onclick={() => apply({ type: 'archive' })}>Archive</button>
      {/if}
      <button type="button" class="btn small" disabled={busy || !selected.length} onclick={() => apply('seen')}>{!selected.length || seen ? 'Mark as seen' : 'Mark as unseen'}</button>
      <button type="button" class="btn small" disabled={busy || !selected.length} onclick={() => (tag = '')}>Add tag</button>
      <button type="button" class="btn small" disabled={busy || !selected.length} onclick={() => apply('pin')}>Pin text offline</button>
    </div>
  {/if}
</div>

<style>
  .selection { display: grid; gap: 0.65rem; padding: 0.35rem; }
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 0.35rem; }
  .actions .btn { flex: 1 1 auto; padding-inline: 0.45rem; }
  h2 { font-size: 1rem; margin-right: auto; }
  .choices { max-height: 46dvh; overflow-y: auto; overscroll-behavior: contain; border-block: 1px solid var(--rule); }
  label { display: flex; align-items: center; gap: 0.8rem; min-height: 2.75rem; padding: 0.55rem; line-height: 1.35; cursor: pointer; overflow-wrap: anywhere; }
  label + label { border-top: 1px solid var(--rule); }
  label:has(:checked) { background: var(--enamel-soft); }
  small { display: block; color: var(--steel); }
  input[type=checkbox] { flex: none; width: 1.15rem; height: 1.15rem; accent-color: var(--enamel); }
  .input { flex: 1 1 8rem; min-width: 0; }
</style>
