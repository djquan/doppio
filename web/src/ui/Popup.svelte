<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import { layout } from '../app/layout.svelte.ts';
  import { pressOutside } from './outside.ts';

  interface Props {
    label: string;
    /** What it belongs to on screen. It opens there, and on a phone at the bottom. */
    from?: DOMRect | null;
    width?: number;
    /** Leave what is behind it as it is, to see it change. */
    clear?: boolean;
    onclose: () => void;
    children: Snippet;
  }
  let { label, from = null, width = 288, clear = false, onclose, children }: Props = $props();

  let root = $state<HTMLDialogElement>();
  let height = $state(0);
  const pos = $derived.by(() => {
    if (layout.nav === 'tabs') return null;
    const w = innerWidth.current!;
    const h = innerHeight.current!;
    const at = from ?? new DOMRect((w - width) / 2, h / 5, width, 0);
    const left = Math.max(12, Math.min(at.right - width, w - width - 12));
    const last = h - height - 12;
    const below = at.bottom + 6;
    const above = at.top - height - 6;
    const top = below <= last ? below : above >= 12 ? above : last;
    return { left, top: Math.max(12, Math.min(top, last)) };
  });

  onMount(() => {
    const dialog = root!;
    const opener = document.activeElement;
    dialog.showModal();
    height = dialog.offsetHeight;
    return () => {
      dialog.close();
      // The browser gives the focus back only when the dialog was still on the page.
      if (document.activeElement === document.body && opener instanceof HTMLElement) opener.focus({ preventScroll: true });
    };
  });
</script>

<dialog bind:this={root} bind:offsetHeight={height} class={[pos ? 'float' : 'sheet', clear && 'clear']} aria-label={label} {onclose} {@attach pressOutside(() => root!.close())} style:left={pos ? `${pos.left}px` : null} style:top={pos ? `${pos.top}px` : null} style:width={pos ? `${width}px` : null}>
  {@render children()}
</dialog>

<style>
  dialog { position: fixed; margin: 0; color: inherit; background: var(--raise); border: 1px solid var(--rule); box-shadow: 0 14px 40px rgb(0 0 0 / 0.22); padding: 0.4rem; max-height: 80dvh; overflow-y: auto; overscroll-behavior: contain; }
  .float { border-radius: 0.7rem; max-height: calc(100dvh - 24px); }
  .float::backdrop { background: none; }
  .sheet { inset: auto 0 0; width: 100%; max-width: none; border-radius: 1rem 1rem 0 0; padding: 0.7rem calc(0.6rem + var(--safe-r)) calc(0.7rem + var(--safe-b)) calc(0.6rem + var(--safe-l)); animation: up 0.18s ease-out; }
  .sheet::backdrop { background: var(--scrim); }
  .sheet.clear::backdrop { background: none; }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  dialog :global(.option) { display: flex; align-items: center; gap: 0.8rem; width: 100%; min-height: 2.75rem; padding: 0 0.8rem; border-radius: 0.45rem; text-align: left; text-decoration: none; }
  dialog :global(.option:hover) { background: var(--enamel-soft); }
  dialog :global(.option[aria-current='page']) { font-weight: 650; background: var(--enamel-soft); }
  dialog :global(.option svg) { color: var(--steel); flex: none; }
  dialog :global(hr) { border: 0; border-top: 1px solid var(--rule); margin: 0.4rem 0.8rem; }
</style>
