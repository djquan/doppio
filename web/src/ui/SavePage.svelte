<script lang="ts">
  import { onMount } from 'svelte';
  import { go } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';

  let { url, title }: { url: string; title?: string } = $props();
  let id = $state<string | null>(null);
  let bad = $state(false);

  onMount(async () => {
    try {
      const u = new URL(url);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') throw new Error('scheme');
      id = (await app.mutations?.saveUrl(u.href, { title })) ?? null;
    } catch {
      bad = true;
    }
  });
</script>

<section class="page">
  {#if bad}
    <h1>That is not a web address</h1>
    <p class="hint">Doppio saves pages that start with http:// or https://.</p>
    <p><a class="btn" href="#/inbox">Go to the inbox</a></p>
  {:else if id}
    <h1>Saved to your inbox</h1>
    <p class="url">{url}</p>
    <p class="hint">The page is being fetched. It is already in your list.</p>
    <p class="acts">
      <button type="button" class="btn primary" onclick={() => go(`#/read/${id}`)}>Read now</button>
      <a class="btn" href="#/inbox">Back to the inbox</a>
    </p>
  {:else}
    <p role="status">Saving.</p>
  {/if}
</section>

<style>
  .page { padding: calc(2rem + var(--safe-t)) 1.2rem; max-width: 34rem; display: grid; gap: 0.9rem; }
  h1 { font-size: 1.5rem; letter-spacing: -0.015em; }
  .url { color: var(--steel); overflow-wrap: anywhere; }
  .acts { display: flex; gap: 0.6rem; flex-wrap: wrap; }
  .acts a { text-decoration: none; }
</style>
