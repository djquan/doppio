<script lang="ts">
  import { tick } from 'svelte';
  import type { Highlight } from '../api/types.ts';
  import { layoutMargin } from '../reader/anchor.ts';

  interface Props {
    /** Highlights that sit in the text, with the distance of their first mark from the top of the article. */
    placed: { highlight: Highlight; top: number }[];
    unplaced: Highlight[];
    height: number;
    onopen: (h: Highlight, el: HTMLElement) => void;
  }
  let { placed, unplaced, height, onopen }: Props = $props();

  let els = $state<Record<string, HTMLElement>>({});
  let laid = $state<Record<string, number>>({});

  $effect(() => {
    const items = placed;
    void tick().then(() => {
      const heights = items.map((p) => ({ id: p.highlight.id, top: p.top, height: els[p.highlight.id]?.offsetHeight ?? 60 }));
      const next = Object.fromEntries(layoutMargin(heights, 10));
      if (JSON.stringify(next) !== JSON.stringify(laid)) laid = next;
    });
  });
</script>

<aside class="margin" aria-label="Highlights in this article" style:min-height={`${height}px`}>
  {#each placed as p (p.highlight.id)}
    <button
      type="button"
      class="note"
      data-ink={p.highlight.color}
      data-for={p.highlight.id}
      bind:this={els[p.highlight.id]}
      style:top={`${laid[p.highlight.id] ?? p.top}px`}
      onclick={(e) => onopen(p.highlight, e.currentTarget)}
    >
      <span class="quote">{p.highlight.quote}</span>
      {#if p.highlight.note}<span class="text">{p.highlight.note}</span>{/if}
      {#if p.highlight.tags.length}<span class="tags">{p.highlight.tags.join('  ')}</span>{/if}
    </button>
  {/each}
  {#if unplaced.length}
    <div class="lost" style:top={`${height + 24}px`}>
      <h2>Not found in the text</h2>
      {#each unplaced as h (h.id)}
        <button type="button" class="note flow" data-ink={h.color} onclick={(e) => onopen(h, e.currentTarget)}>
          <span class="quote">{h.quote}</span>
          {#if h.note}<span class="text">{h.note}</span>{/if}
        </button>
      {/each}
    </div>
  {/if}
</aside>

<style>
  .margin { position: relative; }
  .note { position: absolute; left: 0; right: 0; display: grid; gap: 0.3rem; text-align: left; padding: 0.35rem 0.5rem 0.4rem 0.75rem; border-radius: 0 0.35rem 0.35rem 0; transition: top 0.18s ease-out; }
  .note::before { content: ''; position: absolute; left: 0; top: 0; bottom: 0; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .note:hover { background: var(--enamel-soft); }
  .quote { font-family: var(--font-read); font-size: 0.86rem; line-height: 1.4; color: var(--steel); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; font-style: italic; }
  .text { font-size: 0.92rem; line-height: 1.4; color: var(--ink); white-space: pre-wrap; }
  .tags { font-size: 0.78rem; color: var(--steel); }
  .lost { position: absolute; left: 0; right: 0; display: grid; gap: 0.4rem; }
  .lost h2 { font-size: 0.85rem; color: var(--steel); font-weight: 600; }
  .note.flow { position: relative; }
</style>
