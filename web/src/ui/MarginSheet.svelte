<script lang="ts">
  import type { Highlight } from '../api/types.ts';
  import Icon from './Icon.svelte';

  interface Props {
    highlights: Highlight[];
    unplaced: Set<string>;
    onjump: (h: Highlight) => void;
    onedit: (h: Highlight) => void;
    onclose: () => void;
  }
  let { highlights, unplaced, onjump, onedit, onclose }: Props = $props();
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (onclose(), e.stopPropagation())} />

<section id="sheet" class="sheet" aria-label="Highlights">
  <header>
    <h2>Highlights</h2>
    <button type="button" class="btn quiet small" onclick={onclose}>Close</button>
  </header>
  <div class="list">
    {#if highlights.length === 0}
      <p class="hint">Select text in the article to highlight it. Your highlights collect here.</p>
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
  </div>
</section>

<style>
  .sheet { position: fixed; z-index: 20; left: 0; right: 0; bottom: calc(var(--nav-h) + var(--safe-b)); background: var(--surface); border-top: 1px solid var(--rule); border-radius: 1rem 1rem 0 0; box-shadow: 0 -8px 24px rgb(0 0 0 / 0.1); padding: 0.3rem var(--safe-r) 0 var(--safe-l); animation: up 0.18s ease-out; }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  header { display: flex; align-items: center; justify-content: space-between; padding: 0.2rem 0.6rem 0.2rem 1.1rem; }
  h2 { font-size: 1rem; }
  .list { max-height: 52dvh; overflow-y: auto; padding: 0.2rem 0.8rem 1rem; display: grid; gap: 0.2rem; overscroll-behavior: contain; }
  .item { display: grid; grid-template-columns: 1fr auto; align-items: stretch; position: relative; padding-left: 0.2rem; }
  .item::before { content: ''; position: absolute; left: 0; top: 0.3rem; bottom: 0.3rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .jump { display: grid; gap: 0.25rem; text-align: left; padding: 0.55rem 0.6rem 0.55rem 0.8rem; min-height: 2.75rem; }
  .quote { font-family: var(--font-read); font-style: italic; font-size: 0.92rem; color: var(--steel); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .text { font-size: 0.95rem; white-space: pre-wrap; }
  .edit { width: 2.75rem; display: grid; place-items: center; color: var(--steel); }
  @media (min-width: 900px) { .sheet { left: 14.5rem; } }
</style>
