<script lang="ts">
  import { onMount } from 'svelte';
  import type { Heading } from '../reader/contents.ts';
  import Popup from './Popup.svelte';

  interface Props {
    headings: Heading[];
    /** The one the person is reading, or -1. */
    here: number;
    from: DOMRect | null;
    onpick: (h: Heading) => void;
    onclose: () => void;
  }
  let { headings, here, from, onpick, onclose }: Props = $props();

  let list = $state<HTMLElement>();
  onMount(() => list?.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' }));
</script>

<Popup label="Contents" {from} width={368} {onclose}>
  <header>
    <h2>Contents</h2>
    <button type="button" class="btn quiet small" onclick={onclose}>Close</button>
  </header>
  <ol bind:this={list}>
    {#each headings as h, i (h.start)}
      <li class={[h.depth > 0 && 'deep']} style:--depth={h.depth}>
        <button type="button" aria-current={i === here ? 'location' : undefined} onclick={() => { onclose(); onpick(h); }}>{h.text}</button>
      </li>
    {/each}
  </ol>
</Popup>

<style>
  header { display: flex; align-items: center; justify-content: space-between; padding: 0 0 0.2rem 0.8rem; }
  h2 { font-size: 1rem; }
  ol { list-style: none; margin: 0; padding: 0; }
  button:not(.btn) { width: 100%; min-height: 2.5rem; padding: 0.45rem 0.8rem 0.45rem calc(0.8rem + var(--depth) * 1.1rem); text-align: left; line-height: 1.3; border-radius: 0.45rem; }
  .deep button { color: var(--steel); }
  button:not(.btn):hover { background: var(--enamel-soft); }
  li button[aria-current] { font-weight: 650; background: var(--enamel-soft); color: var(--ink); }
</style>
