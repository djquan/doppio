<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { plural } from '../../src/lib/format.ts';
  import type { Connection } from '../connection.ts';
  import { mayReadKindle } from './control.ts';
  import { tellKindle } from './messages.ts';
  import { notebookOf, SITES, type Site } from './sites.ts';
  import { kindleReading, kindleState, ownerOf, type KindleState, type Progress } from './state.ts';
  import { foundIn, onDay, STOPPED, waitsForPerson } from './words.ts';

  let { to }: { to: Connection } = $props();

  let ready = $state(false);
  let kindle = $state.raw<KindleState | null>(null);
  let progress = $state.raw<Progress | null>(null);
  let site = $state<Site>('https://read.amazon.com');
  let refused = $state(false);
  let heading = $state<HTMLElement>();
  const last = $derived(kindle?.last);

  async function look() {
    const [state, reading] = await Promise.all([kindleState(to), kindleReading()]);
    [kindle, progress] = [state, reading?.progress ?? null];
    ready = true;
  }
  onMount(() => {
    void look();
    void tellKindle({ kindle: 'opened' });
    chrome.storage.onChanged.addListener(look);
    const timer = setInterval(look, 30_000);
    return () => {
      chrome.storage.onChanged.removeListener(look);
      clearInterval(timer);
    };
  });

  async function connect(e: SubmitEvent) {
    e.preventDefault();
    refused = !(await mayReadKindle(site));
    if (refused) return;
    void tellKindle({ kindle: 'connect', site, owner: ownerOf(to) });
    heading?.focus();
  }
  async function leave() {
    await tellKindle({ kindle: 'disconnect' });
    await tick();
    heading?.focus();
  }
</script>

{#if ready}
  <section aria-labelledby="kindle">
    <h2 id="kindle" tabindex="-1" bind:this={heading}>{kindle ? 'Kindle is connected' : 'Kindle highlights'}</h2>
    {#if kindle}
      <div role="status">
        {#if progress}
          <p>{progress.title ? `Reading “${progress.title}”, ${progress.nth} of ${plural(progress.due, 'book')}.` : 'Looking through your notebook.'}</p>
          <p class="hint">You can close this page. It goes slowly so that it is no burden to Amazon.</p>
        {:else}
          {#if last?.stop}<p class="problem">{STOPPED[last.stop]}</p>{/if}
          {#if last && !last.stop}
            <p>Synced {onDay(last.at)}. {foundIn(last)}</p>
          {:else}
            <p>{kindle.syncedAt ? `Last synced ${onDay(kindle.syncedAt)}.` : 'Not synced yet.'}</p>
          {/if}
          {#if last?.hidden}<p class="hint">Amazon does not show the text of {plural(last.hidden, 'highlight')} in the books that were read. Publishers limit how much of a book it hands out, and pictures have no text.</p>{/if}
          {#if last?.failed.length}<p class="problem">Could not read {last.failed.map((book) => book.title).join(', ')}. The next sync tries again.</p>{/if}
          {#if last?.detail}<p class="hint">For whoever repairs it: {last.detail}.</p>{/if}
        {/if}
      </div>
      <p class="buttons">
        {#if waitsForPerson(last?.stop) && !progress}<a class="btn primary" href={notebookOf(kindle.site)} target="_blank" rel="noopener">Open your notebook</a>{/if}
        <button type="button" class={['btn', !waitsForPerson(last?.stop) && 'primary']} disabled={!!progress} onclick={() => tellKindle({ kindle: 'sync', everything: false })}>Sync now</button>
        <button type="button" class="btn" disabled={!!progress} onclick={() => tellKindle({ kindle: 'sync', everything: true })}>Read every book again</button>
        <button type="button" class="btn" onclick={leave}>Disconnect Kindle</button>
      </p>
      <p class="hint">Syncs once a day while Chrome runs, and reads the books that changed. What you edit or delete in Doppio stays that way. What you delete in Kindle stays in Doppio.</p>
    {:else}
      <p>Bring your highlights and notes from Kindle books to Doppio, and keep them up to date. The extension reads your notebook at Amazon in this browser, where you are signed in. It never sees your password.</p>
      <p class="hint">Amazon’s conditions of use rule out programs that collect data from its sites, so this is likely not allowed. The extension reads only your own notes, one page at a time, and gives its name to Amazon. Amazon could still block it or act on your account. Connect only if you accept that.</p>
      <form onsubmit={connect}>
        <label class="field"><span>Your Amazon</span>
          <select class="input" bind:value={site}>{#each SITES as [address, name] (address)}<option value={address}>{name}</option>{/each}</select>
        </label>
        {#if refused}<p class="problem" role="alert">Without that permission the extension cannot read your notebook.</p>{/if}
        <p><button type="submit" class="btn">Connect Kindle</button></p>
      </form>
    {/if}
  </section>
{/if}

<style>
  section { display: grid; gap: 0.8rem; border-top: 1px solid var(--rule); padding-top: 1.6rem; }
  h2 { font-size: 1.1rem; }
  h2:focus { outline: none; }
  div, form { display: grid; gap: 0.6rem; }
  .buttons { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  a.btn { text-decoration: none; }
</style>
