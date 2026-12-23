<script lang="ts">
  import { onMount } from 'svelte';
  import { reading, setReading, SIZES, THEMES, WIDTHS, type Reading } from '../app/prefs.ts';
  import { app, offlineBudget, setOfflineBudget } from '../app/session.svelte.ts';
  import { fromStore } from 'svelte/store';
  import Choices from './Choices.svelte';

  const prefs = fromStore(reading);
  const afters = [['list', 'Go back to the list'], ['next', 'Open the next article']] as const satisfies [Reading['after'], string][];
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
  <Choices joined label="Theme" options={THEMES} value={prefs.current.theme} onpick={(theme) => setReading({ theme })} />
</section>

<section>
  <h2>Text size</h2>
  <Choices joined label="Text size" options={SIZES} value={prefs.current.size} onpick={(size) => setReading({ size })} />
</section>

<section>
  <h2>Line length</h2>
  <Choices joined label="Line length" options={WIDTHS} value={prefs.current.width} onpick={(width) => setReading({ width })} />
</section>

<section aria-label="Preview">
  <div class="prose preview">
    <p>The morning rush comes in waves. A <mark class="hl" data-ink="yellow">good reader keeps what it finds</mark> without asking you to do the work twice, so the page you read is the page you remember.</p>
  </div>
</section>

<section>
  <h2>After you move an article</h2>
  <Choices label="After you move an article" options={afters} value={prefs.current.after} onpick={(after) => setReading({ after })} />
  <p class="hint">This is about archiving an article, or moving it to your inbox or to later, while it is open. With the list beside the article, the next one always opens. J and K always go to the next and the previous article. On a touch screen, swipe the bar at the bottom.</p>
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
  <p class="hint">{stored} {stored === 1 ? 'article is' : 'articles are'} stored now.
    {#if persisted === false}The browser may clear this storage when space runs low. Installing Doppio to your home screen usually prevents that.{/if}
  </p>
</section>

<style>
  .preview { padding: 1rem 1.1rem; background: var(--surface); border: 1px solid var(--rule); border-radius: 0.6rem; }
</style>
