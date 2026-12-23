<script lang="ts">
  import { onMount } from 'svelte';
  import { reading, setReading, type Reading } from '../app/prefs.ts';
  import { app, offlineBudget, setOfflineBudget } from '../app/session.svelte.ts';
  import { fromStore } from 'svelte/store';

  const prefs = fromStore(reading);
  const themes: [Reading['theme'], string][] = [['system', 'Match my device'], ['light', 'Light'], ['dark', 'Dark']];
  const sizes: [Reading['size'], string][] = [['s', 'Small'], ['m', 'Medium'], ['l', 'Large'], ['xl', 'Extra large']];
  const widths: [Reading['width'], string][] = [['narrow', 'Narrow'], ['normal', 'Normal'], ['wide', 'Wide']];
  const afters: [Reading['after'], string][] = [['list', 'Go back to the list'], ['next', 'Open the next article']];
  const budgets = [50, 100, 200, 500];

  // svelte-ignore state_referenced_locally
  let budget = $state(offlineBudget());
  let stored = $state(0);
  let persisted = $state<boolean | null>(null);

  onMount(async () => {
    stored = (await app.replica?.db.count('content')) ?? 0;
    persisted = (await navigator.storage?.persisted?.()) ?? null;
  });
</script>

<section>
  <h2>Theme</h2>
  <div class="choices" role="radiogroup" aria-label="Theme">
    {#each themes as [v, label] (v)}
      <button type="button" role="radio" aria-checked={prefs.current.theme === v} onclick={() => setReading({ theme: v })}>{label}</button>
    {/each}
  </div>
</section>

<section>
  <h2>Text size</h2>
  <div class="choices" role="radiogroup" aria-label="Text size">
    {#each sizes as [v, label] (v)}
      <button type="button" role="radio" aria-checked={prefs.current.size === v} onclick={() => setReading({ size: v })}>{label}</button>
    {/each}
  </div>
</section>

<section>
  <h2>Line length</h2>
  <div class="choices" role="radiogroup" aria-label="Line length">
    {#each widths as [v, label] (v)}
      <button type="button" role="radio" aria-checked={prefs.current.width === v} onclick={() => setReading({ width: v })}>{label}</button>
    {/each}
  </div>
</section>

<section aria-label="Preview">
  <div class="prose preview">
    <p>The morning rush comes in waves. A <mark class="hl" data-ink="yellow">good reader keeps what it finds</mark> without asking you to do the work twice, so the page you read is the page you remember.</p>
  </div>
</section>

<section>
  <h2>After you move an article</h2>
  <div class="choices" role="radiogroup" aria-label="After you move an article">
    {#each afters as [v, label] (v)}
      <button type="button" role="radio" aria-checked={prefs.current.after === v} onclick={() => setReading({ after: v })}>{label}</button>
    {/each}
  </div>
  <p class="hint">This is about archiving an article, or moving it to your inbox or to later, while it is open. J and K always go to the next and the previous article. On a phone, swipe the bar at the bottom.</p>
</section>

<section>
  <h2>Offline</h2>
  <label class="field">
    <span>Articles kept on this device</span>
    <select class="input" bind:value={budget} onchange={() => setOfflineBudget(budget)}>
      {#each budgets as b (b)}<option value={b}>{b}</option>{/each}
    </select>
  </label>
  <p class="hint">Doppio keeps your later list, your inbox and the newest unseen feed items, with their images. Articles with a highlight waiting to be sent are never removed.</p>
  <p class="hint num">{stored} {stored === 1 ? 'article is' : 'articles are'} stored now.
    {#if persisted === false}The browser may clear this storage when space runs low. Installing Doppio to your home screen usually prevents that.{/if}
  </p>
</section>

<style>
  .choices { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  .choices button { min-height: 2.75rem; padding: 0 1rem; border: 1px solid var(--rule); border-radius: 0.5rem; background: var(--raise); font-weight: 560; }
  .choices button[aria-checked='true'] { background: var(--enamel); color: var(--on-enamel); border-color: var(--enamel); }
  .preview { padding: 1rem 1.1rem; background: var(--surface); border: 1px solid var(--rule); border-radius: 0.6rem; max-width: var(--measure); }
</style>
