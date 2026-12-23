<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { pressOutside } from './outside.ts';

  interface Props {
    label: string;
    /** What it belongs to on screen. On a wide screen it opens there, on a phone at the bottom. */
    from?: DOMRect | null;
    onclose: () => void;
    children: Snippet;
  }
  let { label, from = null, onclose, children }: Props = $props();

  const WIDTH = 288;
  let root = $state<HTMLDialogElement>();
  let place = $state<{ left: number; top: number } | null>(null);

  onMount(() => {
    const dialog = root!;
    dialog.showModal();
    if (innerWidth >= 720) float(dialog.getBoundingClientRect().height);
    // Closing gives focus back to what opened it. Taking it off the page does not.
    return () => dialog.close();
  });

  function float(height: number) {
    const at = from ?? new DOMRect((innerWidth - WIDTH) / 2, innerHeight / 5, WIDTH, 0);
    const below = at.bottom + 6;
    place = {
      left: Math.max(12, Math.min(at.right - WIDTH, innerWidth - WIDTH - 12)),
      top: below + height > innerHeight - 12 ? Math.max(12, at.top - height - 6) : below,
    };
  }
</script>

<dialog bind:this={root} class={place ? 'float' : 'sheet'} aria-label={label} {onclose} {@attach pressOutside(() => root!.close())} style:left={place ? `${place.left}px` : null} style:top={place ? `${place.top}px` : null} style:width={place ? `${WIDTH}px` : null}>
  {@render children()}
</dialog>

<style>
  dialog { position: fixed; margin: 0; color: inherit; background: var(--raise); border: 1px solid var(--rule); box-shadow: 0 14px 40px rgb(0 0 0 / 0.22); padding: 0.4rem; max-height: 80dvh; overflow-y: auto; overscroll-behavior: contain; }
  .float { border-radius: 0.7rem; max-height: calc(100dvh - 24px); }
  .float::backdrop { background: none; }
  .sheet { inset: auto 0 0; width: 100%; max-width: none; border-radius: 1rem 1rem 0 0; padding: 0.7rem calc(0.6rem + var(--safe-r)) calc(0.7rem + var(--safe-b)) calc(0.6rem + var(--safe-l)); animation: up 0.18s ease-out; }
  .sheet::backdrop { background: var(--scrim); }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  dialog :global(.option) { display: flex; align-items: center; gap: 0.8rem; width: 100%; min-height: 2.75rem; padding: 0 0.8rem; border-radius: 0.45rem; text-align: left; text-decoration: none; }
  dialog :global(.option:hover) { background: var(--enamel-soft); }
  dialog :global(.option svg) { color: var(--steel); flex: none; }
  dialog :global(hr) { border: 0; border-top: 1px solid var(--rule); margin: 0.4rem 0.8rem; }
</style>
