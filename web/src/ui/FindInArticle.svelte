<script lang="ts">
  import { onMount } from 'svelte';
  import { indexArticle } from '../reader/find.ts';
  import Icon from './Icon.svelte';

  let { body, reveal, close }: { body: HTMLElement; reveal: (range: Range) => void; close: () => void } = $props();
  let field: HTMLInputElement;
  let query = $state('');
  let at = $state(0);
  let revision = $state(0);
  const search = $derived.by(() => {
    void revision;
    return indexArticle(body);
  });
  const matches = $derived(search(query));
  const position = $derived(at < matches.count ? at : 0);

  onMount(() => {
    field.focus({ preventScroll: true });
    // Editing a highlight splits and rejoins text nodes without changing their words.
    const observer = new MutationObserver(() => revision++);
    observer.observe(body, { subtree: true, childList: true, characterData: true });
    return () => observer.disconnect();
  });

  $effect(() => {
    const range = matches.range(position);
    if (!range) return;
    CSS.highlights.set('doppio-find', new Highlight(range));
    reveal(range);
    return () => CSS.highlights.delete('doppio-find');
  });

  function step(by: number) {
    if (matches.count === 1) {
      const only = matches.range(0);
      if (only) reveal(only);
    } else if (matches.count) at = (position + by + matches.count) % matches.count;
  }
  function onKey(event: KeyboardEvent) {
    if (event.isComposing || event.defaultPrevented) return;
    if (event.key === 'Escape' && !document.querySelector('dialog[open]')) {
      event.preventDefault();
      close();
    } else if (event.key === 'Enter' && event.target === field) {
      event.preventDefault();
      step(event.shiftKey ? -1 : 1);
    }
  }
</script>

<svelte:window onkeydown={onKey} />
<div class="find" role="search" aria-label="Find in article">
  <input bind:this={field} type="text" class="input" aria-label="Find in article" placeholder="Find in article" autocomplete="off" spellcheck="false" autocapitalize="off" maxlength="256" enterkeyhint="next" bind:value={query} oninput={() => (at = 0)} />
  <span class="num" role="status" aria-live="polite">{#if query.trim()}{matches.count ? `${position + 1} of ${matches.count}` : 'No matches'}{/if}</span>
  <button type="button" class="btn quiet" aria-label="Previous match" title="Previous match (Shift+Enter)" disabled={matches.count < 2} onclick={() => step(-1)}><Icon name="up" /></button>
  <button type="button" class="btn quiet" aria-label="Next match" title="Next match (Enter)" disabled={matches.count < 2} onclick={() => step(1)}><Icon name="down" /></button>
  <button type="button" class="btn quiet" aria-label="Close find" title="Close find (Escape)" onclick={close}><Icon name="close" /></button>
</div>

<style>
  .find { display: flex; align-items: center; width: min(100%, 36rem); margin-left: auto; }
  input { flex: 1; min-width: 0; }
  .num { font-size: 0.86rem; color: var(--steel); padding-inline: 0.55rem; text-align: center; }
  button { min-width: 44px; min-height: 44px; padding: 0; }
  @container controls (max-width: 21rem) {
    .num { max-width: 4.4rem; padding-inline: 0.25rem; line-height: 1.1; }
  }
  :global(.body::highlight(doppio-find)) { color: var(--on-enamel); background-color: var(--enamel); text-decoration: underline; }
</style>
