<script lang="ts">
  import type { Location } from '../api/types.ts';
  import Icon from './Icon.svelte';
  import type { Neighbours } from './queue.svelte.ts';
  import { swipe } from './swipe.ts';

  interface Props {
    location: Location;
    /** Null when the article was not opened from a list. */
    near: Neighbours | null;
    highlights: number;
    sheetOpen: boolean;
    onmove: (to: Location) => void;
    onstep: (delta: 1 | -1) => void;
    onsheet: () => void;
  }
  let { location, near, highlights, sheetOpen, onmove, onstep, onsheet }: Props = $props();

  const HINT = 24;
  const ENOUGH = 56;
  let dx = $state(0);
  const pulled = $derived(dx < -HINT ? near?.next : dx > HINT ? near?.previous : undefined);
  const swiping = swipe({
    move: (by) => (dx = near ? by : 0),
    end(by) {
      dx = 0;
      if (near && Math.abs(by) >= ENOUGH) onstep(by < 0 ? 1 : -1);
    },
  });
</script>

<div class="bar" role="toolbar" aria-label="Article" {@attach swiping}>
  {#if pulled}<p class={['hint', Math.abs(dx) >= ENOUGH && 'enough']} aria-hidden="true">{dx < 0 ? 'Next' : 'Previous'}: {pulled.title}</p>{/if}
  {#if near}<button type="button" aria-label="Previous article" disabled={!near.previous} onclick={() => onstep(-1)}><Icon name="up" /></button>{/if}
  <button type="button" aria-label="Inbox" aria-pressed={location === 'inbox'} onclick={() => onmove('inbox')}><Icon name="inbox" /></button>
  <button type="button" aria-label="Later" aria-pressed={location === 'later'} onclick={() => onmove('later')}><Icon name="later" /></button>
  <button type="button" aria-label="Archive" aria-pressed={location === 'archive'} onclick={() => onmove('archive')}><Icon name="archive" /></button>
  <button type="button" aria-label={highlights === 1 ? '1 highlight' : `${highlights || 'No'} highlights`} aria-expanded={sheetOpen} aria-controls="sheet" onclick={onsheet}><Icon name="highlights" />{#if highlights}<span class="count num">{highlights}</span>{/if}</button>
  {#if near}<button type="button" aria-label="Next article" disabled={!near.next} onclick={() => onstep(1)}><Icon name="down" /></button>{/if}
</div>

<style>
  .bar { position: fixed; z-index: 21; left: 0; right: 0; bottom: 0; display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); padding: 0 var(--safe-r) var(--safe-b) var(--safe-l); background: var(--surface); border-top: 1px solid var(--rule); touch-action: pan-y; user-select: none; -webkit-user-select: none; }
  button { position: relative; display: grid; place-items: center; min-height: var(--nav-h); color: var(--steel); }
  button[aria-pressed='true'] { color: var(--ink); }
  button[aria-pressed='true']::before { content: ''; position: absolute; top: 0; left: 24%; right: 24%; height: 3px; background: var(--enamel); border-radius: 0 0 3px 3px; }
  .count { position: absolute; top: 0.45rem; left: calc(50% + 0.45rem); font-size: 0.7rem; line-height: 1.1rem; min-width: 1.1rem; padding: 0 0.25rem; text-align: center; background: var(--enamel-soft); color: var(--ink); border-radius: 1rem; }
  .hint { position: absolute; left: 0; right: 0; bottom: 100%; padding: 0.6rem 1.1rem; background: var(--enamel-soft); color: var(--steel); font-weight: 600; font-size: 0.92rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hint.enough { background: var(--enamel); color: var(--on-enamel); }
  @media (min-width: 900px) { .bar { left: 14.5rem; } }
</style>
