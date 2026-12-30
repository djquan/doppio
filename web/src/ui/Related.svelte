<script lang="ts">
  import type { Document } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { hrefFor } from '../app/router.ts';
  import { relatedArticles, type Related } from '../replica/related.ts';
  import Popup from './Popup.svelte';

  let { source, from, onclose }: { source: Document; from: DOMRect; onclose: () => void } = $props();
  const matches = live(() => source, (r, doc, current) => relatedArticles(r.db, doc, current), [] as Related[]);
</script>

<Popup label="Related articles" {from} width={368} {onclose}>
  <header>
    <h2>Related articles</h2>
    <button type="button" class="btn quiet small" onclick={onclose}>Close</button>
  </header>
  {#if !matches.ready}
    <p role="status">Checking downloads…</p>
  {:else if !matches.value.length}
    <p role="status">No other downloads share a tag, author, feed or publication with this article.</p>
  {:else}
    <ul>
      {#each matches.value as { document: doc, reason } (doc.id)}
        <li>
          <a href={hrefFor({ name: 'read', id: doc.id })} onclick={onclose}>
            <span>{doc.title}</span>
            <small>{reason}</small>
          </a>
        </li>
      {/each}
    </ul>
  {/if}
</Popup>

<style>
  header { display: flex; align-items: center; justify-content: space-between; padding-left: 0.8rem; }
  h2 { font-size: 1rem; }
  ul { list-style: none; margin: 0; padding: 0; }
  p, a { display: block; padding: 0.65rem 0.8rem; margin: 0; line-height: 1.35; }
  a { text-decoration: none; border-radius: 0.45rem; overflow-wrap: anywhere; }
  a:hover { background: var(--enamel-soft); }
  p, small { color: var(--steel); font-size: 0.9rem; }
  span, small { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  small { margin-top: 0.2rem; -webkit-line-clamp: 1; line-clamp: 1; }
</style>
