<script lang="ts">
  import { untrack } from 'svelte';
  import type { Highlight } from '../api/types.ts';
  import { byPlace, locationOf } from '../lib/highlight.ts';

  interface Props {
    highlights: Highlight[];
    /** The one the address asks for. */
    sought?: string;
    onopen: (h: Highlight, el: HTMLElement) => void;
  }
  let { highlights, sought, onopen }: Props = $props();

  const inOrder = $derived(highlights.toSorted(byPlace));
  const els: Record<string, HTMLElement | null> = {};
  let flashed = $state('');

  let shown = '';
  $effect(() => {
    if (!sought || sought === shown || !highlights.some((h) => h.id === sought)) return;
    const first = !shown;
    shown = sought;
    untrack(() => {
      const still = first || matchMedia('(prefers-reduced-motion: reduce)').matches;
      els[shown]?.scrollIntoView({ block: 'center', behavior: still ? 'auto' : 'smooth' });
      flashed = shown;
    });
    const timer = setTimeout(() => (flashed = ''), 1300);
    return () => clearTimeout(timer);
  });
</script>

<ol aria-label="Highlights in this book">
  {#each inOrder as h (h.id)}
    <li>
      <button type="button" class={[flashed === h.id && 'flash']} data-ink={h.color} aria-haspopup="dialog" bind:this={els[h.id]} onclick={(e) => onopen(h, e.currentTarget)}>
        {#if h.quote}<span class="quote">{h.quote}</span>{/if}
        {#if h.note}<span class="note">{h.note}</span>{/if}
        <span class="foot"><span class="num">{locationOf(h)}</span>{#each h.tags as t (t)}<span class="tag">{t}</span>{/each}</span>
      </button>
    </li>
  {/each}
</ol>

<style>
  li { border-top: 1px solid var(--rule); }
  li:last-child { border-bottom: 1px solid var(--rule); }
  button { position: relative; display: grid; gap: 0.5rem; width: 100%; padding: 1rem 0.6rem 0.9rem 1.2rem; text-align: left; transition: background 0.3s; }
  button::before { content: ''; position: absolute; left: 0; top: 1rem; bottom: 1rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  button:hover { background: var(--enamel-soft); }
  .flash { background: var(--ink-bg); }
  .quote { font-family: var(--font-read); font-size: var(--read-size); line-height: 1.6; white-space: pre-wrap; }
  .note { line-height: 1.5; white-space: pre-wrap; }
  .foot { display: flex; flex-wrap: wrap; align-items: center; gap: 0.3rem 0.7rem; font-size: 0.82rem; color: var(--steel); }
  .tag { background: var(--enamel-soft); padding: 0.1rem 0.55rem; border-radius: 1rem; }
</style>
