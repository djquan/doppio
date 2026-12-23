<script lang="ts">
  import type { Highlight } from '../api/types.ts';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';

  interface Props {
    highlights: Highlight[];
    unplaced: Set<string>;
    from: DOMRect;
    onjump: (h: Highlight) => void;
    onedit: (h: Highlight) => void;
    onclose: () => void;
  }
  let { highlights, unplaced, from, onjump, onedit, onclose }: Props = $props();
</script>

<Popup label="Highlights" {from} width={368} {onclose}>
  <header>
    <h2>Highlights</h2>
    <button type="button" class="btn quiet small" onclick={onclose}>Close</button>
  </header>
  {#if highlights.length === 0}
    <p class="hint none">Select text in the article to highlight it. Your highlights collect here.</p>
  {/if}
  {#each highlights as h (h.id)}
    <div class="item" data-ink={h.color}>
      <button type="button" class="jump" onclick={() => { onclose(); onjump(h); }}>
        <span class="quote">{h.quote}</span>
        {#if h.note}<span class="text">{h.note}</span>{/if}
        {#if unplaced.has(h.id)}<span class="hint">Not found in the text</span>{/if}
      </button>
      <button type="button" class="edit" aria-label="Edit highlight" onclick={() => { onclose(); onedit(h); }}><Icon name="note" size={20} /></button>
    </div>
  {/each}
</Popup>

<style>
  header { display: flex; align-items: center; justify-content: space-between; padding: 0 0 0.2rem 0.6rem; }
  h2 { font-size: 1rem; }
  .none { padding: 0.2rem 0.6rem 0.8rem; }
  .item { display: grid; grid-template-columns: 1fr auto; align-items: stretch; position: relative; margin: 0 0.4rem 0.2rem; }
  .item::before { content: ''; position: absolute; left: 0; top: 0.3rem; bottom: 0.3rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .jump { display: grid; gap: 0.25rem; text-align: left; padding: 0.55rem 0.6rem 0.55rem 1rem; min-height: 2.75rem; border-radius: 0.4rem; }
  .jump:hover, .edit:hover { background: var(--enamel-soft); }
  .quote { font-family: var(--font-read); font-style: italic; font-size: 0.92rem; color: var(--steel); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .text { font-size: 0.95rem; white-space: pre-wrap; }
  .edit { width: 2.75rem; display: grid; place-items: center; color: var(--steel); border-radius: 0.4rem; }
</style>
