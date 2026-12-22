<script lang="ts">
  import { onMount, tick } from 'svelte';
  import type { Highlight, HighlightColor } from '../api/types.ts';
  import { COLORS } from '../api/types.ts';
  import { rememberInk } from '../app/prefs.ts';
  import Icon from './Icon.svelte';
  import TagEditor from './TagEditor.svelte';

  interface Props {
    highlight: Highlight;
    /** Where on screen the passage is, so the editor can sit beside it. */
    anchor: DOMRect | null;
    suggestions: string[];
    focusNote?: boolean;
    onedit: (patch: { note?: string; color?: HighlightColor; tags?: string[] }) => void;
    ondelete: () => void;
    onclose: () => void;
  }
  let { highlight, anchor, suggestions, focusNote = false, onedit, ondelete, onclose }: Props = $props();

  // svelte-ignore state_referenced_locally
  let note = $state(highlight.note);
  let root = $state<HTMLElement>();
  let area = $state<HTMLTextAreaElement>();
  let copied = $state(false);

  function saveNote() {
    if (note !== highlight.note) onedit({ note });
  }
  function close() {
    saveNote();
    onclose();
  }

  onMount(async () => {
    await tick();
    (focusNote ? area : root?.querySelector<HTMLElement>('[aria-checked="true"]'))?.focus();
  });

  async function copy() {
    const text = note ? `${highlight.quote}\n\n${note}` : highlight.quote;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      area?.focus();
    }
  }

  const pos = $derived.by(() => {
    if (!anchor || innerWidth < 720) return null;
    const w = 340;
    const left = Math.min(Math.max(12, anchor.left + anchor.width / 2 - w / 2), innerWidth - w - 12);
    const below = anchor.bottom + 10;
    const top = below + 330 > innerHeight ? Math.max(12, anchor.top - 340) : below;
    return { left, top, w };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      close();
    }
  }
</script>

<svelte:window />
<div class="scrim" aria-hidden="true" onpointerdown={close}></div>
<div bind:this={root} class={['editor', pos ? 'float' : 'sheet']} role="dialog" aria-label="Edit highlight" tabindex="-1" {onkeydown} style:left={pos ? `${pos.left}px` : null} style:top={pos ? `${pos.top}px` : null} style:width={pos ? `${pos.w}px` : null}>
  <blockquote>{highlight.quote.length > 160 ? highlight.quote.slice(0, 160) + '…' : highlight.quote}</blockquote>
  <div class="inks" role="radiogroup" aria-label="Color">
    {#each COLORS as c (c)}
      <button
        type="button"
        role="radio"
        aria-checked={highlight.color === c}
        aria-label={c}
        data-ink={c}
        class="swatch"
        onclick={() => {
          rememberInk(c);
          onedit({ color: c });
        }}
      ></button>
    {/each}
  </div>
  <label class="field">
    <span>Note</span>
    <textarea class="input" bind:this={area} bind:value={note} onblur={saveNote} placeholder="Why this matters"></textarea>
  </label>
  <div class="field">
    <span>Tags</span>
    <TagEditor tags={highlight.tags} {suggestions} label="Highlight tags" onchange={(tags) => onedit({ tags })} />
  </div>
  <div class="row">
    <button type="button" class="btn small" onclick={copy}><Icon name="copy" size={18} />{copied ? 'Copied' : 'Copy'}</button>
    <button type="button" class="btn small" onclick={() => { ondelete(); }}><Icon name="trash" size={18} />Delete</button>
    <button type="button" class="btn small primary done" onclick={close}>Done</button>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 40; }
  .editor { position: fixed; z-index: 41; background: var(--raise); border: 1px solid var(--rule); box-shadow: 0 14px 40px rgb(0 0 0 / 0.22); padding: 0.9rem 1rem 1rem; display: grid; gap: 0.8rem; max-height: 80dvh; overflow-y: auto; }
  .float { border-radius: 0.7rem; }
  .sheet { left: 0; right: 0; bottom: 0; border-radius: 1rem 1rem 0 0; padding-bottom: calc(1rem + var(--safe-b)); animation: up 0.18s ease-out; }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  blockquote { font-family: var(--font-read); font-style: italic; font-size: 0.95rem; color: var(--steel); border-left: 3px solid var(--rule); padding-left: 0.7rem; }
  .inks { display: flex; gap: 0.5rem; }
  .swatch { width: 2.75rem; height: 2.75rem; border-radius: 50%; background: var(--ink-solid); box-shadow: inset 0 0 0 1.5px var(--steel); }
  .swatch[aria-checked='true'] { box-shadow: inset 0 0 0 2px var(--ink), 0 0 0 3px var(--ground), 0 0 0 5px var(--ink); }
  .row { display: flex; gap: 0.5rem; align-items: center; }
  .done { margin-left: auto; }
</style>
