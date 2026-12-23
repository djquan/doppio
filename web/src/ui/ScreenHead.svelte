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
      <button type="button" class="btn quiet small save" aria-label="Save a link" onclick={() => openSave()}><Icon name="plus" size={20} /><span>Save a link</span></button>
    {/if}
  </div>
  {#if below}<div class="below">{@render below()}</div>{/if}
</header>

<style>
  .head { display: flex; align-items: baseline; gap: 0.8rem; flex-wrap: wrap; padding: calc(0.6rem + var(--safe-t)) 1rem 0.5rem 1.1rem; position: sticky; top: 0; background: var(--ground); z-index: 5; }
  h1 { font-size: 1.5rem; font-weight: 700; letter-spacing: -0.015em; line-height: 1.2; }
  .note { color: var(--steel); font-size: 0.9rem; }
  .tools { margin-left: auto; display: flex; gap: 0.3rem; align-items: center; align-self: center; }
  .below { flex: 1 0 100%; margin: 0 -1rem -0.5rem -1.1rem; padding: 0 1rem 0 1.1rem; border-bottom: 1px solid var(--rule); }
  .save span { display: none; }
  @media (min-width: 560px) { .save span { display: inline; } }
  @media (min-width: 900px) { .head { padding-top: 1rem; } }
</style>
