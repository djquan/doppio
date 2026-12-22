<script lang="ts">
  import { settle } from '../api/client.ts';
  import type { FeedCandidate, Subscription } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { patientFetch } from '../app/identity.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { host } from '../lib/format.ts';
  import { allSubscriptions } from '../replica/queries.ts';
  import { change, changeAndSay } from './change.ts';

  const subs = live(() => 0, (r) => allSubscriptions(r.db), [] as Subscription[]);
  const folders = $derived([...new Set(subs.value.map((s) => s.folder).filter((f): f is string => !!f))].sort());
  const sorted = $derived([...subs.value].sort((a, b) => (a.folder ?? '￿').localeCompare(b.folder ?? '￿') || a.title.localeCompare(b.title)));

  let address = $state('');
  let candidates = $state<FeedCandidate[] | null>(null);
  let finding = $state(false);
  let findProblem = $state('');
  let confirming = $state<string | null>(null);
  let opml = $state<{ added: number; already: number; rejected: string[] } | null>(null);
  let opmlProblem = $state('');

  async function find(e: SubmitEvent) {
    e.preventDefault();
    findProblem = '';
    candidates = null;
    let url = address.trim();
    if (!url) return;
    if (!/^https?:\/\//i.test(url)) url = `https://${url}`;
    finding = true;
    const res = await settle<FeedCandidate[]>(app.engine!.api.POST('/api/v1/subscriptions/discover', { body: { url } }));
    finding = false;
    if (!res.ok) {
      findProblem =
        res.failure.status === 'network'
          ? 'You are offline. Finding a feed needs the server to visit the site.'
          : res.failure.status === 502
            ? 'The site did not answer, or it is not reachable from the server.'
            : res.failure.message;
      return;
    }
    candidates = res.data;
  }

  async function follow(c: FeedCandidate) {
    if (!(await changeAndSay((m) => m.follow(c.feed_url), `Following ${host(c.feed_url)}.`))) return;
    candidates = null;
    address = '';
  }

  /** Why a name or folder that was typed is not stored, by subscription. */
  let editProblems = $state<Record<string, string>>({});

  async function edit(s: Subscription, field: HTMLInputElement, key: 'title' | 'folder') {
    const text = field.value.trim();
    if (key === 'title' && !text) field.value = s.title;
    const same = text === (s[key] ?? '') || (key === 'title' && !text);
    editProblems[s.id] = same ? '' : await change((m) => m.editSubscription(s.id, { [key]: text }));
  }
  async function unfollow(s: Subscription) {
    if (await changeAndSay((m) => m.unfollow(s.id), `Unfollowed ${s.title}.`)) confirming = null;
  }

  async function importFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;
    opml = null;
    opmlProblem = '';
    const res = await settle<{ added: number; already_followed: number; rejected: string[] }>(
      app.engine!.api.POST('/api/v1/opml', { body: await file.text(), bodySerializer: (b) => b as string, headers: { 'content-type': 'text/x-opml' } }),
    );
    input.value = '';
    if (!res.ok) {
      opmlProblem = res.failure.status === 'network' ? 'You are offline. Importing needs the server.' : res.failure.message;
      return;
    }
    opml = { added: res.data.added, already: res.data.already_followed, rejected: res.data.rejected };
    void app.engine?.cycle({ force: true });
  }

  async function exportFile() {
    const res = await patientFetch('/api/v1/opml').catch(() => null);
    if (!res?.ok) {
      toast('Could not export. Check your connection and try again.');
      return;
    }
    const url = URL.createObjectURL(await res.blob());
    const a = document.createElement('a');
    a.href = url;
    a.download = 'doppio-feeds.opml';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  }
</script>

<section>
  <h2>Follow a feed</h2>
  <form class="row" onsubmit={find}>
    <label class="field">
      <span>Site or feed address</span>
      <input class="input" type="text" inputmode="url" placeholder="example.com or https://example.com/feed.xml" bind:value={address} autocomplete="off" autocapitalize="off" spellcheck="false" />
    </label>
    <button class="btn primary" type="submit" disabled={finding || !address.trim()}>{finding ? 'Looking' : 'Find feeds'}</button>
  </form>
  {#if findProblem}<p class="problem" role="alert">{findProblem}</p>{/if}
  {#if candidates}
    {#if candidates.length === 0}
      <p class="hint">No feed found at that address. Try the address of the feed itself.</p>
    {:else}
      <ul class="cands" aria-label="Feeds found">
        {#each candidates as c (c.feed_url)}
          <li>
            <span class="t"><strong>{c.title || host(c.feed_url)}</strong><span class="hint">{c.feed_url}</span></span>
            <button type="button" class="btn small primary" onclick={() => follow(c)}>Follow</button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<section>
  <h2>Your feeds</h2>
  {#if sorted.length === 0}
    <p class="hint">You are not following anything yet. Find a feed above, or import an OPML file below.</p>
  {/if}
  <datalist id="folders">{#each folders as f (f)}<option value={f}></option>{/each}</datalist>
  <ul class="subs">
    {#each sorted as s (s.id)}
      <li>
        <div class="grid">
          <label class="field"><span>Name</span><input class="input" value={s.title} onchange={(e) => edit(s, e.currentTarget, 'title')} /></label>
          <label class="field"><span>Folder</span><input class="input" list="folders" value={s.folder ?? ''} placeholder="None" onchange={(e) => edit(s, e.currentTarget, 'folder')} /></label>
        </div>
        {#if editProblems[s.id]}<p class="problem" role="alert">{editProblems[s.id]}</p>{/if}
        <p class="hint url">{s.feed_url}</p>
        {#if s.problem}<p class="problem">Problem: {s.problem}</p>{/if}
        <div class="acts">
          <a class="btn quiet small" href={`#/feed/${s.id}`}>Show items</a>
          {#if confirming === s.id}
            <button type="button" class="btn small primary" onclick={() => unfollow(s)}>Unfollow {s.title}</button>
            <button type="button" class="btn quiet small" onclick={() => (confirming = null)}>Keep following</button>
          {:else}
            <button type="button" class="btn quiet small" onclick={() => (confirming = s.id)}>Unfollow</button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
</section>

<section>
  <h2>Import and export</h2>
  <p class="hint">OPML is the file other readers use to move feeds. Importing follows every feed in the file.</p>
  <div class="row">
    <label class="btn" for="opml-file">Import an OPML file</label>
    <input id="opml-file" class="sr" type="file" accept=".opml,.xml,text/xml,text/x-opml" onchange={importFile} />
    <button type="button" class="btn" onclick={exportFile}>Export your feeds</button>
  </div>
  {#if opmlProblem}<p class="problem" role="alert">{opmlProblem}</p>{/if}
  {#if opml}
    <p role="status">Followed {opml.added} new {opml.added === 1 ? 'feed' : 'feeds'}. {opml.already} {opml.already === 1 ? 'was' : 'were'} already followed.</p>
    {#if opml.rejected.length}
      <p class="hint">These entries had no usable address: {opml.rejected.join(', ')}</p>
    {/if}
  {/if}
</section>

<style>
  .cands, .subs { display: grid; }
  .cands li { display: flex; align-items: center; gap: 0.8rem; justify-content: space-between; padding: 0.6rem 0; border-bottom: 1px solid var(--rule); }
  .t { display: grid; min-width: 0; }
  .t .hint { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .subs li { display: grid; gap: 0.4rem; padding: 1rem 0; border-bottom: 1px solid var(--rule); }
  .grid { display: grid; grid-template-columns: 1fr; gap: 0.6rem; }
  .url { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acts { display: flex; gap: 0.4rem; flex-wrap: wrap; }
  .acts a { text-decoration: none; }
  label.btn { cursor: pointer; }
  input.sr:focus-visible + .btn, input.sr:focus-visible { outline: 2px solid var(--focus); }
  @media (min-width: 600px) { .grid { grid-template-columns: 1.4fr 1fr; } }
</style>
