<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { closeSave, saveDialog } from '../app/dialogs.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import type { Location } from '../api/types.ts';
  import { fileProblem, fileSize } from '../lib/files.ts';
  import { plural } from '../lib/format.ts';
  import { pageAddress } from '../lib/limits.ts';
  import { uuidv7 } from '../lib/uuid.ts';
  import { sendFile } from '../sync/files.ts';
  import { change, SIGNED_OUT } from './change.ts';
  import Icon from './Icon.svelte';
  import { addSaved, showSaved } from './queue.svelte.ts';

  const dlg = fromStore(saveDialog);
  let dialog = $state<HTMLDialogElement>();
  let url = $state('');
  let problem = $state('');
  let input = $state<HTMLInputElement>();
  let picker = $state<HTMLInputElement>();

  interface Chosen {
    /** Stays the same when it is sent again, so that makes nothing new. */
    id: string;
    file: File;
    problem: string;
  }
  let chosen = $state.raw<Chosen[]>([]);
  let sending = $state<{ name: string; stop: AbortController } | null>(null);
  const good = $derived(chosen.filter((c) => !c.problem));

  /** The title that came with a shared address, unless the address was changed since. */
  const title = $derived(url === dlg.current.url ? dlg.current.title : undefined);

  let shown: File[] | undefined;
  $effect(() => {
    const { open, files, shared } = dlg.current;
    if (open && !dialog?.open) {
      url = dlg.current.url;
      problem = files?.length === 0 ? 'What you shared could not be kept on this device. Choose the file here instead.' : shared && !files && !url ? 'There was no web address in what you shared.' : '';
      dialog?.showModal();
      queueMicrotask(() => input?.select());
    }
    if (open && files !== shown) void choose(files ?? []);
    shown = files;
    if (!open && dialog?.open) dialog.close();
  });

  async function choose(files: File[]) {
    if (sending) return;
    chosen = await Promise.all(files.map(async (file) => ({ id: uuidv7(), file, problem: await fileProblem(file) })));
    if (files.length) problem = '';
  }

  function onclose() {
    sending?.stop.abort();
    chosen = [];
    closeSave();
  }

  const said = (location: Location, n = 1) => `${n > 1 ? `Saved ${plural(n, 'file')}` : 'Saved'} ${location === 'later' ? 'for later' : 'to your inbox'}.`;

  async function saveLink(location: Location) {
    const address = pageAddress(url);
    let id = '';
    let seen = false;
    problem = 'problem' in address ? address.problem : await change(async (m) => {
      id = await m.saveUrl(address.href, { location, title });
      seen = addSaved(id, location);
    });
    if (problem) return;
    closeSave();
    toast(said(location), seen ? undefined : { label: 'Show', run: () => showSaved(id, location) });
  }

  /** One after the other, because the server reads one at a time. What fails stays, to be sent again. */
  async function saveFiles(location: Location) {
    const engine = app.engine;
    if (!engine) return void (problem = SIGNED_OUT);
    problem = '';
    const stop = new AbortController();
    const saved: string[] = [];
    for (const { id, file } of good) {
      sending = { name: file.name, stop };
      const res = await sendFile(engine.api, file, { id, location, signal: stop.signal });
      if (stop.signal.aborted) break;
      if (res.ok) {
        saved.push(res.data.id);
        chosen = chosen.filter((c) => c.id !== id);
      } else if (res.failure.status === 'network') {
        problem = 'The server cannot be reached, so this was not saved. A file can only be saved while you are online.';
        break;
      } else {
        chosen = chosen.map((c) => (c.id === id ? { ...c, problem: res.failure.message } : c));
      }
    }
    if (saved.length) await engine.cycle({ force: true });
    sending = null;
    if (!saved.length) return;
    const seen = saved.map((id) => addSaved(id, location)).every(Boolean);
    toast(said(location, saved.length), seen ? undefined : { label: 'Show', run: () => showSaved(saved[0]!, location) });
    if (!chosen.length && !stop.signal.aborted) closeSave();
  }

  function save(e: SubmitEvent | Event, location: Location = 'inbox') {
    e.preventDefault();
    if (!sending) void (chosen.length ? saveFiles(location) : saveLink(location));
  }
</script>

<dialog bind:this={dialog} {onclose} aria-labelledby="save-title">
  <form onsubmit={save} novalidate>
    <h2 id="save-title">Save a link or file</h2>
    <input class="picker" type="file" accept="application/pdf,.pdf,application/epub+zip,.epub" multiple hidden bind:this={picker} aria-label="PDF or EPUB files" onchange={() => { void choose([...picker!.files!]); picker!.value = ''; }} />
    {#if chosen.length}
      <ul>
        {#each chosen as c (c.id)}
          <li>
            <Icon name="file" />
            <span class="name">{c.file.name}</span>
            <span class="hint num">{fileSize(c.file.size)}</span>
            {#if c.problem}<span class="problem" role="alert">{c.problem}</span>{/if}
          </li>
        {/each}
      </ul>
    {:else}
      {#if title}<p>{title}</p>{/if}
      <label class="field">
        <span>Web address</span>
        <input class="input" type="url" inputmode="url" placeholder="https://" bind:value={url} bind:this={input} autocomplete="off" autocapitalize="off" spellcheck="false" />
      </label>
    {/if}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    {#if sending}
      <p class="hint" role="status">Sending and reading {sending.name}. A long book can take a minute.</p>
    {:else}
      <button type="button" class="btn pick" onclick={() => picker!.click()}><Icon name="file" size={20} />{chosen.length ? 'Choose other files' : 'Choose a PDF or EPUB'}</button>
      {#if !chosen.length}<p class="hint">A page is fetched and cleaned up in the background. It shows up in your list straight away.</p>{/if}
    {/if}
    <div class="row">
      <button type="submit" class="btn primary" disabled={!!sending || (chosen.length > 0 && !good.length)}>Save to inbox</button>
      <button type="button" class="btn" disabled={!!sending || (chosen.length > 0 && !good.length)} onclick={(e) => save(e, 'later')}>Save for later</button>
      <button type="button" class="btn quiet" onclick={() => dialog!.close()}>Cancel</button>
    </div>
  </form>
</dialog>

<style>
  dialog { border: 1px solid var(--rule); border-radius: 0.8rem; background: var(--surface); color: var(--ink); width: min(30rem, calc(100vw - 1.5rem)); padding: 1.2rem 1.3rem; }
  dialog::backdrop { background: var(--scrim); }
  form { display: grid; gap: 0.9rem; }
  h2 { font-size: 1.25rem; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 0.6rem; max-height: 40dvh; overflow-y: auto; }
  li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 0.1rem 0.6rem; }
  li :global(svg) { color: var(--steel); }
  .name { overflow-wrap: anywhere; font-weight: 560; }
  li .problem { grid-column: 2 / -1; }
  .pick { justify-self: start; }
  .row { display: flex; gap: 0.5rem; }
  @media (max-width: 30rem) {
    .row { display: grid; grid-template-columns: 1fr 1fr; }
    .row .btn { padding: 0.3rem 0.4rem; }
    .row .quiet { grid-column: 1 / -1; }
  }
</style>
