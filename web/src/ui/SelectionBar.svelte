<script lang="ts">
  import type { HighlightColor } from '../api/types.ts';
  import { COLORS } from '../api/types.ts';
  import { layout } from '../app/layout.svelte.ts';
  import Icon from './Icon.svelte';

  let { rect, last, onpick, onnote, ondismiss }: { rect: DOMRect; last: HighlightColor; onpick: (c: HighlightColor) => void; onnote: () => void; ondismiss: () => void } = $props();

  /** A touch screen has its own menu above the selection, so this one stays out of its way. */
  const style = $derived.by(() => {
    if (layout.touch || layout.nav === 'tabs') return null;
    const w = 300;
    const left = Math.min(Math.max(8, rect.left + rect.width / 2 - w / 2), innerWidth - w - 8);
    const top = rect.top > 70 ? rect.top - 56 : rect.bottom + 10;
    return { left, top };
  });
</script>

<div
  class={['bar', style ? 'float' : 'dock']}
  role="toolbar"
  aria-label="Highlight the selection"
  tabindex="-1"
  onpointerdown={(e) => e.preventDefault()}
  onmousedown={(e) => e.preventDefault()}
  style:left={style ? `${style.left}px` : null}
  style:top={style ? `${style.top}px` : null}
>
  {#each COLORS as c (c)}
    <button type="button" class="swatch" data-ink={c} aria-label="Highlight {c}" title={c === last ? `${c} (press h)` : c} onclick={() => onpick(c)}></button>
  {/each}
  <button type="button" class="note" onclick={onnote}><Icon name="note" size={20} /><span>Note</span></button>
  <button type="button" class="x" aria-label="Dismiss" onclick={ondismiss}><Icon name="close" size={18} /></button>
</div>

<style>
  .bar { z-index: 30; display: flex; align-items: center; gap: 0.35rem; background: var(--ink); color: var(--ground); border-radius: 0.7rem; padding: 0.3rem 0.4rem; box-shadow: 0 10px 28px rgb(0 0 0 / 0.3); }
  .float { position: fixed; animation: pop 0.12s ease-out; }
  .dock { position: absolute; left: 50%; translate: -50%; width: min(26rem, 100% - 1.2rem); bottom: calc(100% + 0.6rem); justify-content: space-between; padding: 0.3rem 0.5rem; }
  @keyframes pop { from { transform: translateY(4px); opacity: 0; } }
  .swatch { width: 2.75rem; height: 2.75rem; border-radius: 50%; display: grid; place-items: center; }
  .swatch::after { content: ''; width: 1.5rem; height: 1.5rem; border-radius: 50%; background: var(--ink-solid); box-shadow: 0 0 0 1.5px var(--ground); }
  .note, .x { display: inline-flex; align-items: center; gap: 0.35rem; min-height: 2.75rem; padding: 0 0.7rem; border-radius: 0.5rem; font-weight: 560; color: inherit; }
  .x { padding: 0 0.5rem; }
  .note:hover, .x:hover, .swatch:hover { background: rgb(255 255 255 / 0.14); }
  :focus-visible { outline-color: var(--ground); }
</style>
