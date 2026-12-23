<script lang="ts">
  import { untrack } from 'svelte';
  import { settle } from '../api/client.ts';
  import type { Mailbox } from '../api/types.ts';
  import { app } from '../app/session.svelte.ts';
  import { folderName, providerOf, refusesPasswords } from '../lib/mailbox.ts';

  interface Props {
    /** The connection to change, if there is one. */
    mailbox?: Mailbox;
    onconnected: (now: Mailbox) => void;
    oncancel?: () => void;
  }
  let { mailbox, onconnected, oncancel }: Props = $props();

  const IMAPS = 993;
  const had = untrack(() => mailbox);
  let address = $state(had?.username ?? '');
  let password = $state('');
  let folder = $state(folderName(had?.folder ?? 'INBOX'));
  let server = $state(had?.host ?? '');
  let port = $state(had?.port ?? IMAPS);
  let filledIn = untrack(() => providerOf(address)?.server ?? '');
  let busy = $state(false);
  let problem = $state('');

  const provider = $derived(providerOf(address));
  const refused = $derived(refusesPasswords(address));
  /** The server still has the password for the same account, unless that is what went wrong. */
  const kept = $derived(!!had && had.state !== 'stopped' && address.trim() === had.username && server.trim() === had.host && port === had.port);

  function fillIn() {
    problem = '';
    if (provider) [server, port] = [provider.server, IMAPS];
    // The password must not go to the provider of an address that is not there any more.
    else if (server === filledIn) server = '';
    filledIn = provider?.server ?? '';
  }

  async function connect(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    problem = '';
    const res = await settle<Mailbox>(
      app.engine!.api.PUT('/api/v1/mailbox', { body: { host: server, port, username: address, folder, password: password || null } }),
      { state: 'string' },
    );
    busy = false;
    if (res.ok) onconnected(res.data);
    else problem = res.failure.status === 'network' ? 'Doppio cannot be reached. Connecting needs the server.' : res.failure.message;
  }
</script>

<form onsubmit={connect}>
  <label class="field"><span>Mail address</span><input class="input" type="text" inputmode="email" bind:value={address} oninput={fillIn} required placeholder="newsletters@example.com" autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
  {#if refused}
    <p class="problem" role="status">Microsoft does not let other programs sign in to Outlook.com, Hotmail and Live with a password any more. Use a mailbox somewhere else and have the newsletters sent or forwarded there.</p>
  {/if}
  <label class="field"><span>App password</span><input class="input" type="password" bind:value={password} oninput={() => (problem = '')} required={!kept} placeholder={kept ? 'Unchanged' : ''} autocomplete="new-password" /></label>
  <p class="hint">
    This is not your usual password, but one your provider makes for a single program.
    {#if provider}<a href={provider.help} target="_blank" rel="noopener noreferrer">How to get one from {provider.name}</a>.{:else}Look for "app password" in your mail account's security settings.{/if}
    Doppio keeps it on your server and sends it to nobody but the mail server.
  </p>
  <label class="field"><span>Folder</span><input class="input" bind:value={folder} oninput={() => (problem = '')} placeholder="Inbox" autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
  {#if provider?.note}<p class="hint">{provider.note}</p>{/if}
  <div class="server">
    <label class="field"><span>Mail server (IMAP)</span><input class="input" type="text" inputmode="url" bind:value={server} oninput={() => (problem = '')} required placeholder="imap.example.com" autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
    <label class="field"><span>Port</span><input class="input" type="number" min="1" max="65535" bind:value={port} oninput={() => (problem = '')} required /></label>
  </div>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  <div class="row">
    <button type="submit" class="btn primary" disabled={busy}>{busy ? 'Signing in' : 'Connect'}</button>
    {#if oncancel}<button type="button" class="btn quiet" onclick={oncancel}>Cancel</button>{/if}
  </div>
</form>

<style>
  form { display: grid; gap: 0.9rem; }
  .server { display: grid; grid-template-columns: minmax(0, 1fr) 6rem; gap: 0.5rem; }
</style>
