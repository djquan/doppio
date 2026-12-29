<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Brand from '../src/ui/Brand.svelte';
  import Kindle from './kindle/Kindle.svelte';
  import { tellKindle } from './kindle/messages.ts';
  import { check, connect, connection, disconnect, libraryOf, isOpen, mayReach, serverFrom, type Connection } from './connection.ts';
  import { download } from '../src/lib/download.ts';
  import { recoveryCopy, waiting } from './outbox.ts';
  import { tell } from './messages.ts';

  const READ_ONLY = 'This token is read-only. The extension needs one with full access to save and highlight. Create one in Doppio with Read only left off.';

  let count = $state(0);
  let retrying = $state(false);
  $effect(() => {
    count = 0;
    const current = to;
    if (!current) return;
    let generation = 0;
    const refresh = async () => {
      const requested = ++generation;
      const n = await waiting(current);
      if (generation === requested && to === current) count = n;
    };
    chrome.storage.onChanged.addListener(refresh);
    void refresh();
    return () => chrome.storage.onChanged.removeListener(refresh);
  });

  async function keepCopy() {
    if (!to) return;
    const changes = await recoveryCopy(to);
    if (changes.length) download(new Blob([JSON.stringify(changes, null, 2)], { type: 'application/json' }), 'pending-highlights.json');
  }

  async function again() {
    if (!to || retrying) return;
    retrying = true;
    try {
      await tell({ kind: 'retry', library: libraryOf(to) });
    } finally {
      retrying = false;
    }
  }

  let ready = $state(false);
  let to = $state.raw<Connection | null>(null);
  let address = $state('');
  let token = $state('');
  let problem = $state('');
  let busy = $state(false);
  let heading = $state<HTMLElement>();
  let first = $state<HTMLInputElement>();
  const server = $derived(serverFrom(address));

  onMount(async () => {
    to = await connection();
    address = to?.server ?? '';
    ready = true;
    if (!to) return;
    const who = await check(to);
    if (who.ok) {
      if (to && !to.userId) to = { ...to, userId: who.data.id };
      return;
    }
    if ((who.failure.status !== 401 && who.failure.status !== 403)) return;
    to = null;
    problem = who.failure.status === 401 ? 'Doppio does not accept the token any more. Create a new one.' : READ_ONLY;
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    problem = '';
    const destination = server;
    const secret = token.trim();
    if (!destination) return void (problem = 'Enter a server address without a username or password, such as https://doppio.example.net.');
    busy = true;
    try {
      if (!(await mayReach(destination))) return void (problem = 'Without that permission the extension cannot send pages to Doppio.');
      const who = await connect(destination, secret);
      if (who.ok) {
        to = await connection();
        token = '';
        await tick();
        heading?.focus();
      } else if (who.failure.status === 401) problem = 'Doppio does not know this token. Copy it again, or create a new one.';
      else if (who.failure.status === 403) problem = READ_ONLY;
      else if (who.failure.status === 'network') problem = `No Doppio answers at ${destination}. Check the address, and that this computer can open it.`;
      else problem = who.failure.message;
    } catch {
      problem = 'Chrome could not finish connecting. Check the extension permissions and try again.';
    } finally {
      busy = false;
    }
  }

  async function leave() {
    await tellKindle({ kindle: 'disconnect' });
    await disconnect(to!);
    await tell({ kind: 'disconnect' });
    to = null;
    await tick();
    first?.focus();
  }
</script>

<main>
  <header><Brand size={32} /><h1>Save to Doppio</h1></header>
  {#if ready && to}
    <section>
      <h2 tabindex="-1" bind:this={heading}>Connected as {to.username}</h2>
      <p>{to.server}</p>
    </section>
    {#if count}
      <section aria-label="Pending highlights">
        <p role="status">{count} highlight {count === 1 ? 'change' : 'changes'} waiting to send.</p>
        <p class="hint">Chrome keeps these changes on this device and retries while connected to this account.</p>
        <button type="button" class="btn" disabled={retrying} onclick={again}>{retrying ? 'Retrying…' : 'Retry now'}</button>
        <button type="button" class="btn" onclick={keepCopy}>Download pending changes</button>
      </section>
    {/if}
    <p>Press the Doppio button in the toolbar, or Alt+Shift+D, to save the page you are on. Doppio gets the page as you see it, also when it is behind a login. Chrome keeps new buttons behind the puzzle piece. Pin it there.</p>
    <p>Then select text on the page to highlight it. Alt+Shift+H highlights the selection at once, and saves the page first if you have not. It goes on until you leave the page or press Stop. Chrome lists both shortcuts, and lets you change them, under <strong>chrome://extensions/shortcuts</strong>.</p>
    <p class="hint">The extension reads a page only when you press the button or a shortcut. It cannot save pictures that need your login, or what a page shows inside a frame.</p>
    <p><button type="button" class="btn" onclick={leave}>Disconnect</button></p>
    <p class="hint">The token stays valid in Doppio until you revoke it there.</p>
    <Kindle {to} />
  {:else if ready}
    <form onsubmit={submit}>
      <label class="field"><span>Address of your Doppio</span><input class="input" bind:this={first} bind:value={address} disabled={busy} required placeholder="https://doppio.example.net" autocomplete="off" autocapitalize="off" spellcheck="false" inputmode="url" /></label>
      {#if server && isOpen(server)}<p class="hint">This address has no https. Others on the network could read the token and the pages you save.</p>{/if}
      <label class="field"><span>API token</span><input class="input" type="password" bind:value={token} disabled={busy} required autocomplete="off" /></label>
      <p class="hint">Create one in Doppio under {#if server}<a href="{server}/#/settings/account" target="_blank" rel="noopener">Settings, Account</a>{:else}Settings, Account{/if}, with Read only left off. It is shown only once.</p>
      {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
      <p><button type="submit" class="btn primary" disabled={busy}>Connect</button></p>
    </form>
  {/if}
</main>

<style>
  main { max-width: 34rem; margin: 0 auto; padding: 3rem 1.2rem; display: grid; gap: 1.2rem; }
  header { display: flex; align-items: center; gap: 0.7rem; }
  h1 { font-size: 1.6rem; letter-spacing: -0.01em; }
  h2 { font-size: 1.1rem; }
  h2:focus { outline: none; }
  form { display: grid; gap: 1rem; }
</style>
