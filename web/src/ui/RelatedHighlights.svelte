<script lang="ts">
  import { live } from '../app/live.svelte.ts';
  import { hrefFor } from '../app/router.ts';
  import { relatedView } from '../replica/highlight-view.ts';
  import Popup from './Popup.svelte';

  let { id, from, onclose }: { id: string; from: DOMRect; onclose: () => void } = $props();
  const matches = live(() => id, (r, key) => relatedView(r.db, key), []);
</script>

<Popup {from} {onclose} label="Related highlights" width={420}>
  <div>
    <h2>Related highlights</h2>
    <p class="hint">From other articles and books in your library</p>
    {#each matches.value as { mark, shared, title } (mark.id)}
      <a href={hrefFor({ name: 'read', id: mark.document_id, highlight: mark.id })} onclick={onclose}>
        <strong>{title}</strong>
        <span>{mark.quote || mark.note}</span>
        <small>Tagged {shared.join(', ')}</small>
      </a>
    {:else}
      {#if matches.ready}<p>No other passages share these tags.</p>{/if}
    {/each}
    <button class="btn quiet small" type="button" onclick={onclose}>Close</button>
  </div>
</Popup>

<style>
  div { display: grid; grid-template-columns: minmax(0, 1fr); padding: 0.5rem; gap: 0.3rem; overflow-wrap: anywhere; }
  h2 { font-size: 1.1rem; }
  a { display: grid; padding: 0.7rem 0.5rem; gap: 0.25rem; text-decoration: none; border-top: 1px solid var(--rule); }
  a:hover { background: var(--enamel-soft); }
  strong, span { display: -webkit-box; -webkit-box-orient: vertical; overflow: hidden; -webkit-line-clamp: 2; line-clamp: 2; }
  strong { font-size: 0.92rem; }
  span { font-family: var(--font-read); }
  small { color: var(--steel); }
  button { justify-self: end; }
</style>
