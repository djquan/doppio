<script lang="ts">
  import type { Snippet } from 'svelte';
  import { openSave } from '../app/dialogs.ts';
  import Icon from './Icon.svelte';

  let { title, note, children, below, showSave = true }: { title: string; note?: string; children?: Snippet; below?: Snippet; showSave?: boolean } = $props();
</script>

<header class="head">
  <h1>{title}</h1>
  {#if note}<p class="note num">{note}</p>{/if}
  <div class="tools">
    {@render children?.()}
    {#if showSave}
      <button type="button" class="btn quiet small" aria-label="Save a link or file" title="Save a link or file" onclick={() => openSave()}><Icon name="plus" size={20} /><span class="word">Save</span></button>
    {/if}
  </div>
  {#if below}<div class="below">{@render below()}</div>{/if}
</header>

<style>
  .head { display: flex; align-items: center; gap: 0.1rem 0.8rem; flex-wrap: wrap; padding: calc(0.6rem + var(--safe-t)) 0.6rem 0.5rem 1.1rem; position: sticky; top: 0; background: var(--ground); z-index: 5; }
  h1 { font-size: 1.5rem; font-weight: 700; letter-spacing: -0.015em; line-height: 1.2; }
  .note { color: var(--steel); font-size: 0.9rem; white-space: nowrap; padding-top: 0.35rem; }
  .tools { margin-left: auto; display: flex; gap: 0.1rem; align-items: center; }
  .below { flex: 1 0 100%; margin: 0 -0.6rem -0.5rem -1.1rem; padding: 0 0.6rem 0 1.1rem; border-bottom: 1px solid var(--rule); }
  .tools :global(.btn .word) { display: none; }
  @container side (max-width: 22rem) {
    .head { column-gap: 0.4rem; padding-inline: 0.75rem 0.4rem; }
    .tools :global(.btn.small:has(svg)) { width: 2.75rem; padding-inline: 0; }
    .below { margin-inline: -0.75rem -0.4rem; }
  }
  @container side (min-width: 34rem) {
    .head { padding-top: calc(1rem + var(--safe-t)); }
    .tools :global(.btn .word) { display: inline; }
  }
</style>
