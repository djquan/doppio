<script lang="ts">
  import { onMount } from 'svelte';
  import { live } from '../app/live.svelte.ts';
  import { patientFetch } from '../app/identity.ts';
  import { app } from '../app/state.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { reading, setReading, SIZES, THEMES, WIDTHS, type Reading } from '../app/prefs.ts';
  import { hrefFor } from '../app/router.ts';
  import { offlineBudget, setOfflineBudget } from '../app/session.svelte.ts';
  import { fileSize } from '../lib/files.ts';
  import { offlineStatus } from '../replica/queries.ts';
  import { keepOfflineMedia } from '../sync/pin-media.ts';
  import { fromStore } from 'svelte/store';
  import { changeAndSay } from './change.ts';
  import Choices from './Choices.svelte';

  const prefs = fromStore(reading);
  const afters = [['list', 'Go back to the list'], ['next', 'Open the next article']] as const satisfies [Reading['after'], string][];
  const budgets = [50, 100, 200, 500];

  // svelte-ignore state_referenced_locally
  let budget = $state(offlineBudget());
  const copies = live(() => null, (r, _, current) => offlineStatus(r.db, current), { stored: 0, pins: [] });
  let usage = $state<number | undefined>();
  let persisted = $state<boolean | null>(null);
  let retrying = $state<string | undefined>();

  async function retry(id: string) {
    const r = app.replica;
    const engine = app.engine;
    if (!r || !engine || retrying) return;
    if (!navigator.onLine) return toast('Downloads will resume when you reconnect.');
    retrying = id;
    try {
      const info = await r.db.get('contentInfo', id);
      if (!info || !r.open) return;
      const done = await keepOfflineMedia(r, engine.api, [id], new Map([[id, info]]), {
        fetchImage: patientFetch, caches: globalThis.caches,
      });
      if (r.open && !done) toast('Some images are still missing. Check your connection and available space.');
    } catch {
      if (r.open) toast('Could not save the download. Check your connection and available space.');
    } finally {
      retrying = undefined;
    }
  }

  onMount(async () => {
    persisted = (await navigator.storage?.persisted?.().catch(() => null)) ?? null;
  });

  $effect(() => {
    if (!copies.ready || !copies.value) return;
    let active = true;
    const timer = setTimeout(async () => {
      const estimate = await navigator.storage?.estimate?.().catch(() => undefined);
      if (active) usage = estimate?.usage;
    }, 250);
    return () => {
      active = false;
      clearTimeout(timer);
    };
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
  <p class="hint">Doppio downloads up to five recent unfinished reads from any device first, then Later, Inbox and unseen feed articles. Use More actions → Pin text offline to keep an article outside this limit. For a PDF, choose Save all PDF pages offline to include every page image.</p>
  {#if copies.ready}
    <p class="hint num">{copies.value.stored} {copies.value.stored === 1 ? 'article is' : 'articles are'} stored now.
      {#if usage != null}This site uses about {fileSize(usage)} on this device.{/if}
      {#if persisted === false}Your browser may clear local copies if space runs low.{/if}
    </p>
  {/if}
  {#if copies.value.pins.length}
    <h3>Pinned on this device</h3>
    <ul>
      {#each copies.value.pins as pin (pin.id)}
        <li>
          <div>
            <a href={hrefFor({ name: 'read', id: pin.id })}>{pin.title}</a>
            <p class="hint">{pin.status}</p>
            {#if pin.retry}
              <button type="button" class="btn quiet" disabled={!!retrying} aria-label="Retry download of {pin.title}" onclick={() => retry(pin.id)}>{retrying === pin.id ? 'Retrying…' : 'Retry download'}</button>
            {/if}
          </div>
          <button type="button" class="btn quiet" aria-label="Unpin {pin.title}" onclick={() => changeAndSay((m) => m.pinOffline(pin.id, false), 'Offline pin removed.')}>Unpin</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .preview { padding: 1rem 1.1rem; background: var(--surface); border: 1px solid var(--rule); border-radius: 0.6rem; }
  h3 { font-size: 1rem; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; align-items: center; justify-content: space-between; gap: 0.75rem; padding: 0.65rem 0; border-top: 1px solid var(--rule); }
  li div { min-width: 0; overflow-wrap: anywhere; }
  li button { flex: none; }
</style>
