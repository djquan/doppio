<script lang="ts">
  import { settle } from '../api/client.ts';
  import type { Mailbox, Subscription } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { isNewsletter } from '../lib/feeds.ts';
  import { ago, plural } from '../lib/format.ts';
  import { folderName, stateOf } from '../lib/mailbox.ts';
  import { allSubscriptions } from '../replica/queries.ts';
  import MailboxForm from './MailboxForm.svelte';

  /** How often to ask whether a running check is done. */
  const POLL_MS = 1500;

  const subs = live(() => 0, (r) => allSubscriptions(r.db), [] as Subscription[]);
  const senders = $derived(subs.value.filter(isNewsletter).length);

  let mailbox = $state.raw<Mailbox | null>(null);
  let problem = $state('');
  let changing = $state(false);
  let sure = $state(false);
  let busy = $state(false);

  const api = () => app.engine!.api;
  const reason = (failure: { status: number | 'network'; message: string }) =>
    failure.status === 'network' ? 'You are offline. The mailbox is looked after by the server.' : failure.message;

  async function load() {
    const res = await settle<Mailbox>(api().GET('/api/v1/mailbox'), { state: 'string' });
    problem = res.ok ? '' : reason(res.failure);
    if (res.ok) mailbox = res.data;
  }
  // Look again when the app reaches the server after it could not.
  const synced = $derived(app.status.lastSyncedAt);
  $effect(() => {
    void synced;
    void load();
  });
  // While a check runs, bring in the articles as they arrive.
  $effect(() => {
    if (mailbox?.state !== 'checking') return;
    const timer = setInterval(() => void load().then(() => app.engine?.cycle({ force: true })), POLL_MS);
    return () => clearInterval(timer);
  });

  function connected(now: Mailbox) {
    mailbox = now;
    changing = false;
    toast('Connected. Your newsletters are on their way.');
  }

  async function check() {
    busy = true;
    const res = await settle<Mailbox>(api().POST('/api/v1/mailbox/check'), { state: 'string' });
    busy = false;
    if (res.ok) mailbox = res.data;
    else problem = reason(res.failure);
  }

  async function disconnect() {
    busy = true;
    const res = await settle<undefined>(api().DELETE('/api/v1/mailbox'), 'nothing');
    busy = false;
    if (!res.ok) {
      problem = reason(res.failure);
      return;
    }
    sure = changing = false;
    toast('Disconnected. Doppio has deleted the password.');
    await load();
  }

  async function show(sender: Mailbox['muted'][number]) {
    const res = await settle<Subscription>(api().POST('/api/v1/mailbox/unmute', { body: { address: sender.address } }), { id: 'string' });
    if (!res.ok) {
      toast(reason(res.failure));
      return;
    }
    toast(`Showing ${sender.name} again.`);
    void app.engine?.cycle({ force: true });
    await load();
  }
</script>

<section>
  <h2>Newsletters</h2>
  <p class="hint">Doppio can read the mailbox your newsletters go to. Every mail becomes an article, and every sender shows up among your feeds. Doppio only reads. It never changes, marks, moves or deletes a mail.</p>
  {#if mailbox?.state === 'disconnected'}
    <p class="hint">Use a mailbox that gets nothing else, such as a second free account, or a folder that a filter fills. Doppio shows every mail that is in the folder.</p>
    <MailboxForm onconnected={connected} />
  {:else if mailbox}
    <div class="box">
      <p class="who"><strong>{mailbox.username}</strong><span class="hint">Folder {folderName(mailbox.folder ?? '')} at {mailbox.host}</span></p>
      <p role="status">{stateOf(mailbox, ago)}</p>
      {#if mailbox.problem}<p class="problem">{mailbox.problem}</p>{/if}
      {#if senders}<p class="hint">Newsletters from {plural(senders, 'sender')} are <a href="#/settings/feeds">among your feeds</a>.</p>{/if}
      {#if sure}
        <p class="hint">Doppio deletes the password and stops checking. The newsletters you have stay here.</p>
        <div class="row">
          <button type="button" class="btn small primary" disabled={busy} onclick={disconnect}>Disconnect the mailbox</button>
          <button type="button" class="btn small quiet" onclick={() => (sure = false)}>Stay connected</button>
        </div>
      {:else if !changing}
        <div class="row">
          {#if mailbox.state === 'stopped'}
            <button type="button" class="btn small primary" onclick={() => (changing = true)}>Connect again</button>
          {:else}
            <button type="button" class="btn small" disabled={busy || mailbox.state === 'checking'} onclick={check}>Check now</button>
            <button type="button" class="btn small quiet" onclick={() => (changing = true)}>Change</button>
          {/if}
          <button type="button" class="btn small quiet" onclick={() => (sure = true)}>Disconnect</button>
        </div>
      {/if}
    </div>
    {#if changing}<MailboxForm {mailbox} onconnected={connected} oncancel={() => (changing = false)} />{/if}
  {/if}
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
</section>

{#if mailbox?.muted.length}
  <section>
    <h2>Senders you do not see</h2>
    <p class="hint">Doppio leaves out their mails. They are still in your mailbox.</p>
    <ul class="muted" aria-label="Senders you do not see">
      {#each mailbox.muted as m (m.address)}
        <li>
          <span class="who"><strong>{m.name}</strong>{#if m.name !== m.address}<span class="hint">{m.address}</span>{/if}</span>
          <button type="button" class="btn quiet small" aria-label="Show {m.name} again" onclick={() => show(m)}>Show again</button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .box { display: grid; gap: 0.7rem; background: var(--surface); border: 1px solid var(--rule); border-radius: 0.6rem; padding: 0.9rem 1rem; }
  .who { display: grid; min-width: 0; overflow-wrap: anywhere; }
  .muted li { display: flex; justify-content: space-between; align-items: center; gap: 0.8rem; padding: 0.5rem 0; border-bottom: 1px solid var(--rule); }
  .muted .btn { flex: none; }
</style>
