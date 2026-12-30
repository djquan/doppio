<script lang="ts">
  import { onMount } from 'svelte';
  import { settle } from '../api/client.ts';
  import type { ApiToken } from '../api/types.ts';
  import { cachedUser } from '../app/identity.ts';
  import { live } from '../app/live.svelte.ts';
  import { app, logout, pendingCount } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { PASSWORD_MIN } from '../lib/limits.ts';
  import { ago } from '../lib/format.ts';
  import { download } from '../lib/download.ts';

  let current = $state('');
  let next = $state('');
  let pwProblem = $state('');
  let pwBusy = $state(false);

  let tokens = $state<ApiToken[] | null>(null);
  let tokenName = $state('');
  let readOnly = $state(false);
  let created = $state<{ name: string; secret: string } | null>(null);
  let tokenProblem = $state('');

  let invite = $state<{ code: string; expires: number } | null>(null);
  let inviteProblem = $state('');

  let pending = $state(0);
  let confirmOut = $state(false);
  const recovered = live(() => null, (r) => r.db.getAllKeys('recovered'), []);
  let clearing = $state.raw<number[]>();

  async function downloadRecovered() {
    const replica = app.replica!;
    try {
      const rows = await replica.db.getAll('recovered');
      if (!rows.length || app.replica !== replica) return;
      download(new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json' }), 'doppio-recovered-highlights.json');
    } catch {
      toast('Could not download your highlights. The copies are still here.');
    }
  }

  async function clearRecovered() {
    if (!clearing) return;
    const replica = app.replica!;
    try {
      const tx = replica.db.transaction('recovered', 'readwrite');
      await Promise.all([tx.done, ...clearing.map((key) => tx.store.delete(key))]);
      replica.bus.emit(['recovered']);
      clearing = undefined;
    } catch {
      toast('Could not clear the recovered highlights.');
    }
  }

  const api = () => app.engine!.api;

  async function loadTokens() {
    const res = await settle<ApiToken[]>(api().GET('/api/v1/tokens'));
    tokens = res.ok ? res.data : [];
    if (!res.ok && res.failure.status === 'network') tokenProblem = 'You are offline. Tokens are listed by the server.';
  }
  onMount(() => void loadTokens());
  $effect(() => {
    void app.status;
    let active = true;
    void pendingCount().then((n) => {
      if (active) pending = n;
    }).catch(() => {
      if (active) toast('Could not check for unsent changes.');
    });
    return () => { active = false; };
  });

  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    pwBusy = true;
    pwProblem = '';
    const res = await settle<undefined>(api().PUT('/api/v1/me/password', { body: { current_password: current, new_password: next } }));
    pwBusy = false;
    if (!res.ok) {
      pwProblem = res.failure.status === 'network' ? 'You are offline.' : res.failure.status === 401 || res.failure.status === 403 ? 'The current password is not right.' : res.failure.message;
      return;
    }
    current = next = '';
    toast('Password changed.');
  }

  async function makeToken(e: SubmitEvent) {
    e.preventDefault();
    tokenProblem = '';
    const res = await settle<ApiToken & { secret: string }>(api().POST('/api/v1/tokens', { body: { name: tokenName.trim(), read_only: readOnly } }));
    if (!res.ok) {
      tokenProblem = res.failure.message;
      return;
    }
    created = { name: res.data.name, secret: res.data.secret };
    tokenName = '';
    readOnly = false;
    await loadTokens();
  }

  async function revoke(t: ApiToken) {
    const res = await settle<undefined>(api().DELETE('/api/v1/tokens/{id}', { params: { path: { id: t.id } } }));
    if (res.ok) {
      tokens = tokens?.filter((x) => x.id !== t.id) ?? null;
      toast(`Revoked ${t.name}.`);
    } else tokenProblem = res.failure.message;
  }

  async function makeInvite() {
    inviteProblem = '';
    const res = await settle<{ code: string; expires_at: number }>(api().POST('/api/v1/invites'));
    if (!res.ok) {
      inviteProblem = res.failure.message;
      return;
    }
    invite = { code: res.data.code, expires: res.data.expires_at };
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast('Copied.');
    } catch {
      toast('Could not copy. Select the text and copy it by hand.');
    }
  }

  async function signOut() {
    const replica = app.replica;
    if (!replica?.open) return;
    const warnedOf = pending;
    const copies = new Set(recovered.value);
    try {
      const [changes, keys] = await Promise.all([pendingCount(), replica.db.getAllKeys('recovered')]);
      if (!replica.open || app.replica !== replica || cachedUser()?.id !== replica.userId || !confirmOut) return;
      pending = changes;
      if (pending > warnedOf || keys.some((key) => !copies.has(key))) {
        replica.bus.emit(['recovered']);
        return;
      }
    } catch {
      toast('Could not check for unsent changes. You are still signed in.');
      return;
    }
    const { serverReached } = await logout();
    if (!serverReached) toast('Signed out on this device. The server could not be reached, so Doppio will tell it as soon as it answers.');
  }
  const link = $derived(invite ? `${location.origin}/#/join/${invite.code}` : '');
</script>

<section>
  <h2>Signed in</h2>
  <p>{app.user?.username}{#if app.user?.is_admin}, admin{/if}</p>
</section>

<section>
  <h2>Password</h2>
  <form class="row" onsubmit={changePassword}>
    <label class="field"><span>Current password</span><input class="input" type="password" bind:value={current} required autocomplete="current-password" /></label>
    <label class="field"><span>New password</span><input class="input" type="password" bind:value={next} required minlength={PASSWORD_MIN} autocomplete="new-password" /></label>
    <button class="btn" type="submit" disabled={pwBusy}>Change password</button>
  </form>
  <p class="hint">A new password needs at least {PASSWORD_MIN} characters.</p>
  {#if pwProblem}<p class="problem" role="alert">{pwProblem}</p>{/if}
</section>

<section>
  <h2>API tokens</h2>
  <p class="hint">A token lets another app or script use your account. Send it as a Bearer token. An AI assistant that speaks MCP connects to <span class="address">{location.origin}/mcp</span>.</p>
  {#if created}
    <div class="secret" role="status">
      <p><strong>Copy the token for {created.name} now.</strong> It is shown only once.</p>
      <code>{created.secret}</code>
      <p><button type="button" class="btn small" onclick={() => copy(created!.secret)}>Copy token</button> <button type="button" class="btn quiet small" onclick={() => (created = null)}>I have copied it</button></p>
    </div>
  {/if}
  <form class="row" onsubmit={makeToken}>
    <label class="field"><span>Name</span><input class="input" bind:value={tokenName} required placeholder="Browser extension" autocomplete="off" /></label>
    <label class="check"><input type="checkbox" bind:checked={readOnly} /><span>Read only <span class="hint">It sees everything and changes nothing. Best for an AI assistant.</span></span></label>
    <button class="btn" type="submit">Create token</button>
  </form>
  {#if tokenProblem}<p class="problem" role="alert">{tokenProblem}</p>{/if}
  {#if tokens}
    {#if tokens.length === 0}<p class="hint">No tokens yet.</p>{/if}
    <ul class="tokens">
      {#each tokens as t (t.id)}
        <li>
          <span class="t"><strong>{t.name}</strong><span class="hint">{t.read_only ? 'Read only. ' : ''}Created {ago(t.created_at)}{#if t.last_used_at}. Last used {ago(t.last_used_at)}{:else}. Never used{/if}</span></span>
          <button type="button" class="btn quiet small" onclick={() => revoke(t)} aria-label="Revoke {t.name}">Revoke</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<section>
  <h2>Browser extension</h2>
  <p class="hint">In Chrome on a computer, one press saves the page you are on, also when it is behind a login, and lets you highlight on it. It needs a token from above, not a read-only one.</p>
  <ol class="steps">
    <li><a href="/doppio-extension.zip" download>Download the extension</a> and unpack it to a folder that stays.</li>
    <li>Open <strong>chrome://extensions</strong> and turn on Developer mode.</li>
    <li>Press Load unpacked and choose the folder.</li>
  </ol>
</section>

{#if app.user?.is_admin}
  <section>
    <h2>Invite someone</h2>
    <p class="hint">An invite code works once and lasts seven days. Whoever uses it gets their own library.</p>
    <p><button type="button" class="btn" onclick={makeInvite}>Create an invite</button></p>
    {#if inviteProblem}<p class="problem" role="alert">{inviteProblem}</p>{/if}
    {#if invite}
      <div class="secret" role="status">
        <p><strong>Share this link.</strong> It is shown only once and expires {new Date(invite.expires).toLocaleDateString()}.</p>
        <code>{link}</code>
        <p>Or the code: <code class="inline">{invite.code}</code></p>
        <p><button type="button" class="btn small" onclick={() => copy(link)}>Copy link</button></p>
      </div>
    {/if}
  </section>
{/if}

{#if recovered.value.length}
  <section>
    <h2>Recovered highlights</h2>
    <p>This device kept {recovered.value.length === 1 ? 'one local copy' : `${recovered.value.length} local copies`} after a sync problem. Open the article and choose <strong>More actions &gt; Recovered highlights</strong> to restore a passage. Upload the file again first if it’s missing.</p>
    <p>Download the quotes, notes, colors and tags as JSON before signing out. Check that restored highlights have synced before clearing these copies.</p>
    <p class="row">
      <button class="btn" type="button" onclick={downloadRecovered}>Download recovered highlights</button>
      {#if !clearing}
        <button class="btn quiet" type="button" onclick={() => (clearing = recovered.value)}>Clear recovered highlights</button>
      {/if}
    </p>
    {#if clearing}
      <p class="problem">Delete {clearing.length === 1 ? 'this local copy' : `these ${clearing.length} local copies`}? This cannot be undone.</p>
      <p class="row">
        <button class="btn" type="button" onclick={clearRecovered}>Delete local copies</button>
        <button class="btn quiet" type="button" onclick={() => (clearing = undefined)}>Keep highlights</button>
      </p>
    {/if}
  </section>
{/if}

<section>
  <h2>Sign out</h2>
  <p class="hint">Signing out removes this person's articles and highlights from this device. Synced copies stay on the server.</p>
  {#if recovered.value.length}<p class="problem">Signing out also deletes the recovered highlights on this device.</p>{/if}
  {#if pending > 0}<p class="problem">{pending} {pending === 1 ? 'change has' : 'changes have'} not been sent yet. Signing out now discards {pending === 1 ? 'it' : 'them'}.</p>{/if}
  {#if confirmOut}
    <p class="row"><button type="button" class="btn primary" onclick={signOut}>{pending || recovered.value.length ? 'Discard and sign out' : 'Sign out'}</button><button type="button" class="btn quiet" onclick={() => (confirmOut = false)}>Stay signed in</button></p>
  {:else}
    <p><button type="button" class="btn" onclick={() => (confirmOut = true)}>Sign out</button></p>
  {/if}
</section>

<style>
  .secret { background: var(--surface); border: 1px solid var(--steel); border-radius: 0.6rem; padding: 0.9rem 1rem; display: grid; gap: 0.6rem; }
  code { font-family: ui-monospace, Menlo, monospace; font-size: 0.9rem; background: var(--raise); padding: 0.5rem 0.6rem; border-radius: 0.4rem; border: 1px solid var(--rule); overflow-wrap: anywhere; user-select: all; }
  code.inline { padding: 0.1rem 0.4rem; }
  .address { font-weight: 560; user-select: all; }
  .check { flex: 1 1 100%; display: flex; gap: 0.6rem; align-items: baseline; padding: 0.4rem 0; }
  .check input { accent-color: var(--enamel); inline-size: 1.1rem; block-size: 1.1rem; flex: none; translate: 0 0.15rem; }
  .tokens li { display: flex; justify-content: space-between; align-items: center; gap: 0.8rem; padding: 0.6rem 0; border-bottom: 1px solid var(--rule); }
  .t { display: grid; }
  .tokens .btn { flex: none; }
  .steps { padding-left: 1.2rem; display: grid; gap: 0.4rem; }
  .steps li { list-style: decimal; }
</style>
