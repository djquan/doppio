<script lang="ts">
  import { settle } from '../api/client.ts';
  import type { FeedCandidate, OpmlResult, Subscription } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { OPML_BYTES } from '../lib/limits.ts';
  import { host } from '../lib/format.ts';
  import { download } from '../lib/download.ts';
  import { allSubscriptions } from '../replica/queries.ts';
  import { addressOf, byFolder, isNewsletter, nameOf } from '../lib/feeds.ts';
  import { changeAndSay } from './change.ts';
  import FeedEditor from './FeedEditor.svelte';
  import FeedRules from './FeedRules.svelte';
  import Icon from './Icon.svelte';

  const subs = live(() => 0, (r) => allSubscriptions(r.db), [] as Subscription[]);
  const folders = $derived(byFolder(subs.value));

  let address = $state('');
  let candidates = $state<FeedCandidate[] | null>(null);
  let finding = $state(false);
  let findProblem = $state('');
  let editing = $state.raw<{ id: string; from: DOMRect } | null>(null);
  const edited = $derived(editing && subs.value.find((s) => s.id === editing?.id));
  let opml = $state<OpmlResult | null>(null);
  let importing = $state(false);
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

  async function importFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    const engine = app.engine;
    if (!file || !engine || importing) return;
    opml = null;
    opmlProblem = '';
    if (file.size > OPML_BYTES) {
      opmlProblem = 'OPML files can be up to 5 MiB.';
      return;
    }
    importing = true;
    try {
      const text = await file.text().catch(() => null);
      if (engine !== app.engine) return;
      if (text === null) {
        opmlProblem = 'That file could not be read.';
        return;
      }
      const res = await settle<OpmlResult>(
        engine.api.POST('/api/v1/opml', { body: text, bodySerializer: () => text, headers: { 'content-type': 'text/x-opml' } }),
        { added: 'number', already_followed: 'number', rejected: 'list' },
      );
      if (engine !== app.engine) return;
      if (!res.ok) {
        opmlProblem = res.failure.status === 'network' ? 'You are offline. Importing needs the server.' : res.failure.message;
        return;
      }
      opml = res.data;
      void engine.cycle({ force: true });
    } finally {
      importing = false;
    }
  }

  async function exportFile() {
    const engine = app.engine;
    if (!engine) return;
    const res = await engine.api.GET('/api/v1/opml', { parseAs: 'blob' }).catch(() => null);
    if (engine !== app.engine) return;
    if (!res?.data || res.data.type.split(';')[0] !== 'text/x-opml') {
      toast('Could not export. Check your connection and try again.');
      return;
    }
    download(res.data, 'doppio-feeds.opml');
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

<FeedRules subs={subs.value} />

<section>
  <h2>Your feeds</h2>
  {#if subs.ready && subs.value.length === 0}
    <p class="hint">You are not following anything yet. Find a feed above, or import an OPML file below.</p>
  {/if}
  {#each folders as f (f.name)}
    {#if f.name !== null || folders.length > 1}<h3>{f.name ?? 'No folder'}</h3>{/if}
    <ul class="subs">
      {#each f.feeds as s (s.id)}
        <li>
          <a class="t" href={`#/feed/${s.id}`}><strong>{#if isNewsletter(s)}<span class="mail"><Icon name="mail" size={16} /><span class="sr">Newsletter</span></span>{/if}{nameOf(s)}</strong><span class="hint">{addressOf(s)}</span></a>
          <button type="button" class="btn quiet small" aria-label="Edit {nameOf(s)}" onclick={(e) => (editing = { id: s.id, from: e.currentTarget.getBoundingClientRect() })}>Edit</button>
          {#if s.problem}<p class="problem">Problem: {s.problem}</p>{/if}
        </li>
      {/each}
    </ul>
  {/each}
</section>

{#if editing && edited}<FeedEditor feed={edited} subs={subs.value} from={editing.from} onclose={() => (editing = null)} />{/if}

<section>
  <h2>Import and export</h2>
  <p class="hint">OPML is the file other readers use to move feeds. Importing follows every feed in the file. Newsletters are not part of it.</p>
  <div class="row">
    <label class="btn" for="opml-file">{importing ? 'Importing…' : 'Import an OPML file'}</label>
    <input id="opml-file" class="sr" type="file" accept=".opml,.xml,text/xml,text/x-opml" disabled={importing} onchange={importFile} />
    <button type="button" class="btn" onclick={exportFile}>Export your feeds</button>
  </div>
  {#if opmlProblem}<p class="problem" role="alert">{opmlProblem}</p>{/if}
  {#if opml}
    <p role="status">Followed {opml.added} new {opml.added === 1 ? 'feed' : 'feeds'}. {opml.already_followed} {opml.already_followed === 1 ? 'was' : 'were'} already followed.</p>
    {#if opml.rejected.length}
      <p class="hint">These entries had no usable address: {opml.rejected.join(', ')}</p>
    {/if}
  {/if}
</section>

<style>
  .cands, .subs { display: grid; }
  .cands li, .subs li { display: flex; flex-wrap: wrap; align-items: center; gap: 0.3rem 0.8rem; justify-content: space-between; padding: 0.5rem 0; border-bottom: 1px solid var(--rule); }
  .t { flex: 1; display: grid; min-width: 0; text-decoration: none; }
  a.t:hover strong { text-decoration: underline; }
  .t .hint { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mail { color: var(--steel); vertical-align: -0.15rem; margin-right: 0.35rem; }
  .subs .problem { flex-basis: 100%; }
  h3 { font-size: 0.95rem; color: var(--steel); margin-bottom: -0.6rem; }
  label.btn { cursor: pointer; }
  input.sr:focus-visible + .btn, input.sr:focus-visible { outline: 2px solid var(--focus); }
</style>
