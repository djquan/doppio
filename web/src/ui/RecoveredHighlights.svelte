<script lang="ts">
  import type { Document, Highlight } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { alreadyInArticle, type RecoveredHighlight } from '../lib/highlight.ts';
  import { fold } from '../lib/search.ts';
  import { change } from './change.ts';
  import Popup from './Popup.svelte';

  let { article, marks, from, onclose }: {
    article: Document;
    marks: Highlight[];
    from: DOMRect;
    onclose: () => void;
  } = $props();

  const owner = app.replica;
  const copies = live(
    () => article.title,
    async (r, title) => {
      const tx = r.db.transaction('recovered');
      const [keys, rows] = await Promise.all([tx.store.getAllKeys(), tx.store.getAll()]);
      return rows.map((copy, i) => ({ key: keys[i]!, copy }))
        .sort((a, b) => Number(b.copy.title === title) - Number(a.copy.title === title));
    },
    [] as { key: number; copy: RecoveredHighlight }[],
  );
  let busy = $state(false);
  let problem = $state('');
  let limit = $state(10);
  let query = $state('');
  const fields = $derived(copies.value.map(({ copy }) => fold([copy.title, copy.quote, copy.note, ...copy.tags].join(' '))));
  const matches = $derived.by(() => {
    if (!query.trim()) return copies.value;
    const words = fold(query.trim()).split(/\s+/).slice(0, 12);
    return copies.value.filter((_, i) => words.every((word) => fields[i]!.includes(word)));
  });

  async function restore(key: number) {
    if (!owner?.open || owner !== app.replica || busy) return;
    busy = true;
    problem = await change((m) => m.restoreRecovered(article.id, key));
    busy = false;
  }
</script>

<Popup label="Recovered highlights" {from} width={440} {onclose}>
  <div class="copies">
    <header>
      <h2>Recovered highlights</h2>
      <button type="button" class="btn quiet small" onclick={onclose}>Close</button>
    </header>
    <p>Restore to <strong>{article.title || 'Untitled article'}</strong>. If Doppio can’t place the quote, it stays in this article’s highlights.</p>
    <p class="hint">Local copies stay in Settings &gt; Account until you clear them or sign out.</p>
    {#if copies.value.length > 10 || query}
      <input class="input" type="search" aria-label="Filter recovered highlights" placeholder="Filter by title, quote, note or tag"
        bind:value={query} oninput={() => (limit = 10)} />
    {/if}
    {#if problem}<p role="alert">{problem}</p>{/if}
    {#each matches.slice(0, limit) as { key, copy } (key)}
      <section data-ink={copy.color}>
        <h3>{copy.title || 'Untitled article'}</h3>
        <blockquote>{copy.quote}</blockquote>
        {#if copy.note}<p class="note">{copy.note}</p>{/if}
        {#if copy.tags.length}<p class="hint">{copy.tags.join(' · ')}</p>{/if}
        {#if alreadyInArticle(marks, copy)}
          <p class="hint" role="status">Already in this article</p>
        {:else if copy.quote.trim()}
          <button type="button" class="btn small" disabled={busy} onclick={() => restore(key)}>Restore to this article</button>
        {:else}
          <p class="hint">This copy has no quote. Download the note in Settings &gt; Account.</p>
        {/if}
      </section>
    {:else}
      <p role="status">{!copies.ready ? 'Loading…' : copies.value.length ? 'No matching highlights.' : 'No recovered highlights on this device.'}</p>
    {/each}
    {#if limit < matches.length}
      <button class="btn quiet" type="button" onclick={() => (limit += 10)}>Show more highlights</button>
    {/if}
  </div>
</Popup>

<style>
  .copies, section { display: grid; gap: 0.65rem; overflow-wrap: anywhere; }
  .copies { padding: 0.5rem; }
  header { display: flex; align-items: center; justify-content: space-between; gap: 0.6rem; }
  h2 { font-size: 1.1rem; }
  h3 { font-size: 0.95rem; }
  section { border-top: 1px solid var(--rule); padding-top: 0.8rem; }
  section button { justify-self: start; }
  blockquote { margin: 0; border-left: 3px solid var(--ink-solid); padding-left: 0.6rem; font-family: var(--font-read); }
  .note, blockquote { max-height: 10rem; overflow: auto; white-space: pre-wrap; }
</style>
