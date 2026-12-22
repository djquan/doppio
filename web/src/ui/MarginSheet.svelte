<script lang="ts">
  import type { Highlight } from '../api/types.ts';
  import Icon from './Icon.svelte';

  interface Props {
    highlights: Highlight[];
    unplaced: Set<string>;
    onjump: (h: Highlight) => void;
    onedit: (h: Highlight) => void;
  }
  let { highlights, unplaced, onjump, onedit }: Props = $props();

  let open = $state(false);
  let dragFrom: number | null = null;
  let dragged = false;

  function down(e: PointerEvent) {
    dragFrom = e.clientY;
    dragged = false;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (dragFrom === null) return;
    const dy = e.clientY - dragFrom;
    if (Math.abs(dy) > 36) {
      open = dy < 0;
      dragged = true;
      dragFrom = null;
    }
  }
  function up() {
    dragFrom = null;
  }
  function click() {
    if (dragged) {
      dragged = false;
      return;
    }
    open = !open;
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && open && ((open = false), e.stopPropagation())} />

<section class={['sheet', open && 'open']} aria-label="Highlights">
  <button type="button" class="grip" aria-expanded={open} aria-controls="sheet-list" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onclick={click}>
    <span class="bar" aria-hidden="true"></span>
    <span class="label">
      <Icon name="highlights" size={20} />
      {highlights.length === 0 ? 'No highlights yet' : highlights.length === 1 ? '1 highlight' : `${highlights.length} highlights`}
      <Icon name="up" size={18} />
    </span>
  </button>
  <div id="sheet-list" class="list" hidden={!open}>
    {#if highlights.length === 0}
      <p class="hint">Select text in the article to highlight it. Your highlights collect here.</p>
    {/if}
    {#each highlights as h (h.id)}
      <div class="item" data-ink={h.color}>
        <button type="button" class="jump" onclick={() => { open = false; onjump(h); }}>
          <span class="quote">{h.quote}</span>
          {#if h.note}<span class="text">{h.note}</span>{/if}
          {#if unplaced.has(h.id)}<span class="hint">Not found in the text</span>{/if}
        </button>
        <button type="button" class="edit" aria-label="Edit highlight" onclick={() => { open = false; onedit(h); }}><Icon name="note" size={20} /></button>
      </div>
    {/each}
  </div>
</section>

<style>
  .sheet { position: fixed; z-index: 25; left: 0; right: 0; bottom: 0; background: var(--surface); border-top: 1px solid var(--rule); border-radius: 1rem 1rem 0 0; box-shadow: 0 -8px 24px rgb(0 0 0 / 0.1); padding: 0 var(--safe-r) var(--safe-b) var(--safe-l); transition: transform 0.2s ease-out; }
  .grip { display: grid; justify-items: center; gap: 0.25rem; width: 100%; min-height: 3.5rem; padding: 0.4rem 1rem 0.2rem; touch-action: none; }
  .bar { width: 2.5rem; height: 4px; border-radius: 2px; background: var(--steel); opacity: 0.6; }
  .label { display: inline-flex; align-items: center; gap: 0.5rem; font-weight: 600; font-size: 0.95rem; }
  .open .label :global(svg:last-child) { transform: rotate(180deg); }
  .list { max-height: 58dvh; overflow-y: auto; padding: 0.2rem 0.8rem 1rem; display: grid; gap: 0.2rem; overscroll-behavior: contain; }
  .list[hidden] { display: none; }
  .item { display: grid; grid-template-columns: 1fr auto; align-items: stretch; position: relative; padding-left: 0.2rem; }
  .item::before { content: ''; position: absolute; left: 0; top: 0.3rem; bottom: 0.3rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .jump { display: grid; gap: 0.25rem; text-align: left; padding: 0.55rem 0.6rem 0.55rem 0.8rem; min-height: 2.75rem; }
  .quote { font-family: var(--font-read); font-style: italic; font-size: 0.92rem; color: var(--steel); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .text { font-size: 0.95rem; white-space: pre-wrap; }
  .edit { width: 2.75rem; display: grid; place-items: center; color: var(--steel); }
</style>
