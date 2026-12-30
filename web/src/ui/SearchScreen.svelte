<script lang="ts" module>
  import type { SearchHit, SearchScope } from '../api/types.ts';
  import type { Replica } from '../replica/replica.ts';

  type Source = 'online' | 'waiting' | 'offline' | 'unsupported';

  /** Show results immediately on Back, but never reuse them after signing out. */
  const recent = new WeakMap<Replica, { q: string; scope?: SearchScope; hits: SearchHit[]; mode: Source }>();

  /** Milliseconds the server has before this device's own results are shown. */
  const PATIENCE = 1000;
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { settle } from '../api/client.ts';
  import { live } from '../app/live.svelte.ts';
  import { localSearch } from '../app/local-search.ts';
  import { layout } from '../app/layout.svelte.ts';
  import { fromStore } from 'svelte/store';
  import { go, hrefFor, route } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { age, progressLabel, siteOf } from '../lib/format.ts';
  import { fromKindle } from '../lib/highlight.ts';
  import { continueReading, findDocuments, offlineStatus } from '../replica/queries.ts';
  import Choices from './Choices.svelte';
  import ScreenHead from './ScreenHead.svelte';

  let { q = '', scope }: { q?: string; scope?: SearchScope } = $props();

  // svelte-ignore state_referenced_locally
  let text = $state(q);
  const replica = app.replica!;
  const device = localSearch(replica);
  const last = recent.get(replica);
  // svelte-ignore state_referenced_locally
  const known = last?.q === q && last.scope === scope ? last : null;
  let hits = $state.raw<SearchHit[]>(known?.hits ?? []);
  let mode = $state<'idle' | Source>(known?.mode ?? 'idle');
  let searching = $state(false);
  /** The words that what is on screen was found with. */
  // svelte-ignore state_referenced_locally
  let foundWith = $state(known?.q ?? '');
  let input = $state<HTMLInputElement>();
  let turn = 0;
  let scan: AbortController | undefined;
  /** The address this screen last went by. Another one is a step in the history. */
  // svelte-ignore state_referenced_locally
  let asked = { q, scope };
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** What is open beside the results. */
  const at = fromStore(route);
  const open = $derived(at.current.name === 'read' ? hrefFor(at.current) : '');
  const link = (href: string) => ({ href, 'aria-current': href === open ? ('true' as const) : undefined });

  /** The server may not know of a deletion yet. A highlight from elsewhere can bring an article back. */
  const gone = live(
    () => app.deleted,
    async (r, ids) => {
      const back = new Set((await findDocuments(r.db, [...ids])).flatMap((d) => (d ? [d.id] : [])));
      return new Set([...ids].filter((id) => !back.has(id)));
    },
    new Set<string>(),
  );
  const shown = $derived(hits.filter((h) => !gone.value.has(h.type === 'document' ? h.document.id : h.highlight.document_id)));
  const idle = $derived(!text.trim() && mode === 'idle' && !searching && scope !== 'highlights');
  const unfinished = live(
    () => idle,
    async (r, show, current) => show ? continueReading(r.db, current) : [],
    [],
  );
  const saved = live(
    () => idle,
    async (r, show, current) => show ? (await offlineStatus(r.db, current)).pins.filter((p) => p.current) : [],
    [],
  );
  const pinned = $derived(new Set(saved.value.map((p) => p.id)));
  const shelf = $derived(saved.value.filter((p) => !unfinished.value.some((d) => d.id === p.id))
    .sort((a, b) => a.title.localeCompare(b.title)));
  let shownPins = $state(20);

  const idOf = (h: SearchHit) => h.type === 'document' ? `document:${h.document.id}` : `highlight:${h.highlight.id}`;

  async function run(query: string, filter: SearchScope | undefined) {
    scan?.abort();
    const mine = ++turn;
    if (filter !== asked.scope) {
      hits = [];
      mode = 'idle';
      foundWith = '';
    }
    asked = { q: query, scope: filter };
    if (!query.trim()) {
      hits = [];
      mode = 'idle';
      searching = false;
      return;
    }
    const show = (found: SearchHit[], from: Source) => {
      const focused = document.activeElement?.closest('.hits a')?.getAttribute('href');
      hits = [...new Map(found.map((h) => [idOf(h), h])).values()];
      mode = from;
      foundWith = query;
      // A row that moves loses the focus.
      if (focused) void tick().then(() => {
        if (document.activeElement === document.body) document.querySelector<HTMLElement>(`.hits a[href="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
      });
      recent.set(replica, { q: query, scope: filter, hits, mode });
    };
    const current = () => mine === turn && searching && replica.open;
    let stored: Promise<SearchHit[]> | undefined;
    const showStored = async (from: Exclude<Source, 'online'>) => {
      if (!stored) {
        scan = new AbortController();
        stored = device.find(query, filter, scan.signal);
      }
      const found = await stored;
      if (current()) show(found, from);
    };
    searching = true;
    const slow = setTimeout(() => {
      if (current()) void showStored('waiting');
    }, PATIENCE);
    const res = await settle<{ hits: SearchHit[] }>(app.engine!.api.GET('/api/v1/search', { params: { query: { q: query, scope: filter, limit: 30 } } }));
    clearTimeout(slow);
    if (!current()) return;
    if (!res.ok) await showStored('offline');
    else if (filter && res.data.hits.some((h) => h.type !== (filter === 'articles' ? 'document' : 'highlight'))) {
      // Older servers ignore scope. Filtering a combined page would hide matches below the limit.
      await showStored('unsupported');
    } else show(res.data.hits, 'online');
    if (mine === turn) {
      searching = false;
      scan?.abort();
    }
  }

  function submit(event?: SubmitEvent, choice: SearchScope | 'all' = scope ?? 'all') {
    event?.preventDefault();
    clearTimeout(timer);
    const filter = choice === 'all' ? undefined : choice;
    go(hrefFor({ name: 'search', q: text, scope: filter }), { replace: true });
    void run(text, filter);
  }

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(submit, 200);
  }

  $effect(() => {
    if (q === asked.q && scope === asked.scope) return;
    clearTimeout(timer);
    text = q;
    void run(q, scope);
  });

  onMount(() => {
    if (!open && (!q || !layout.touch)) input?.focus({ preventScroll: true });
    if (q) void run(q, scope);
    return () => {
      clearTimeout(timer);
      scan?.abort();
      device.close();
      turn += 1;
    };
  });
</script>

<ScreenHead title="Search" showSave={false} />

<form class="bar" role="search" onsubmit={submit}>
  <label class="sr" for="search-q">Search articles and highlights</label>
  <input id="search-q" class="input" type="search" placeholder="Search articles and highlights" bind:value={text} bind:this={input} oninput={onInput} autocomplete="off" enterkeyhint="search" />
  <Choices label="Search in" joined options={[['all', 'All'], ['articles', 'Articles'], ['highlights', 'Highlights']]} value={scope ?? 'all'} onpick={(choice) => submit(undefined, choice)} />
</form>

{#if mode === 'unsupported'}
  <p class="offline" role="status">This server doesn’t support filtered search yet. Showing matches stored on this device.</p>
{:else if mode === 'offline'}
  <p class="offline" role="status">You are offline, so this only looks at articles, downloaded text, highlights and notes on this device.</p>
{:else if mode === 'waiting'}
  <p class="offline" role="status">The server has not answered yet. Showing matches on this device, including downloaded text.</p>
{/if}

<ul class="hits" aria-busy={searching && foundWith !== text}>
  {#each shown as hit (idOf(hit))}
    <li>
      {#if hit.type === 'document'}
        <a class="hit" {...link(hrefFor({ name: 'read', id: hit.document.id }))}>
          <span class="title">{hit.document.title}</span>
          <span class="snip">{#each hit.snippet as p, k (k)}{#if p.matched}<b>{p.text}</b>{:else}{p.text}{/if}{/each}</span>
          <span class="meta">{fromKindle(hit.document) ? hit.document.author : siteOf(hit.document)} <span class="num">{age(hit.document.sort_at)}</span></span>
        </a>
      {:else}
        <a class="hit mark" data-ink={hit.highlight.color} {...link(hrefFor({ name: 'read', id: hit.highlight.document_id, highlight: hit.highlight.id }))}>
          <span class="title">{hit.document_title}</span>
          <span class="snip quote">{#each hit.snippet as p, k (k)}{#if p.matched}<b>{p.text}</b>{:else}{p.text}{/if}{/each}</span>
          <span class="meta">Highlight</span>
        </a>
      {/if}
    </li>
  {/each}
</ul>

{#if mode !== 'idle' && foundWith === text && shown.length === 0}
  <p class="empty">Nothing matches {text}. Try fewer words, or the start of a word.</p>
{:else if idle && unfinished.value.length}
  <section aria-labelledby="resume-title">
    <h2 id="resume-title">Continue reading</h2>
    <ul>
      {#each unfinished.value as doc (doc.id)}
        <li>
          <a class="hit" {...link(hrefFor({ name: 'read', id: doc.id }))}>
            <span class="title">{doc.title}</span>
            <span class="meta">
              <span class="num">{doc.scan?.count ? `Page ${doc.scan.page} of ${doc.scan.count}` : progressLabel(doc.progress)}</span>
              {siteOf(doc)}
              {#if pinned.has(doc.id)}<span>Pinned offline</span>
              {:else if doc.scan}<span>{doc.scan.saved ? 'Page saved offline' : 'Needs connection'}</span>{/if}
            </span>
          </a>
        </li>
      {/each}
    </ul>
  </section>
{:else if mode === 'idle' && !searching && (!idle || (unfinished.ready && saved.ready && !shelf.length))}
  <p class="empty">Type a few words. Every word has to match, and the last one can be a start of a word.</p>
{/if}
{#if idle && unfinished.ready && shelf.length}
  <section aria-labelledby="pinned-title">
    <h2 id="pinned-title">Pinned offline</h2>
    <ul>
      {#each shelf.slice(0, shownPins) as pin (pin.id)}
        <li>
          <a class="hit" {...link(hrefFor({ name: 'read', id: pin.id }))}>
            <span class="title">{pin.title || 'Untitled article'}</span>
          </a>
        </li>
      {/each}
    </ul>
    {#if shelf.length > shownPins}
      <button type="button" class="btn quiet" onclick={() => (shownPins += 20)}>Show more pins</button>
    {/if}
  </section>
{/if}

<style>
  section { max-width: 46rem; }
  h2 { padding: 1rem 1.1rem 0.35rem; font-size: 1rem; }
  section .meta { flex-wrap: wrap; gap: 0.1rem 0.9rem; }
  .bar { display: grid; gap: 0.6rem; padding: 0.4rem 1.1rem 0.8rem; max-width: 46rem; }
  .input::-webkit-search-cancel-button {
    appearance: none; width: 1.25rem; height: 1.25rem; margin-left: 0.5rem; cursor: pointer;
    background:
      linear-gradient(45deg, transparent 47%, var(--steel) 47% 53%, transparent 53%) center / 0.9rem 0.9rem no-repeat,
      linear-gradient(-45deg, transparent 47%, var(--steel) 47% 53%, transparent 53%) center / 0.9rem 0.9rem no-repeat;
  }
  .offline { margin: 0 1.1rem 0.8rem; max-width: 46rem; font-size: 0.9rem; border-left: 3px solid var(--ink); padding-left: 0.6rem; }
  @container side (min-width: 72rem) { .hits { display: grid; grid-template-columns: 1fr 1fr; column-gap: 1.5rem; } }
  .hit { position: relative; display: grid; gap: 0.15rem; padding: 0.7rem 1.1rem; border-bottom: 1px solid var(--rule); text-decoration: none; }
  .hit:is(:hover, [aria-current]) { background: var(--enamel-soft); }
  .hit[aria-current] { box-shadow: inset 3px 0 0 var(--enamel); }
  .hit.mark::before { content: ''; position: absolute; left: 0.5rem; top: 0.8rem; bottom: 0.8rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .title { font-weight: 650; line-height: 1.3; }
  .snip { color: var(--steel); font-size: 0.93rem; line-height: 1.45; }
  .snip b { color: var(--ink); font-weight: 700; text-decoration: underline; text-decoration-thickness: 2px; text-underline-offset: 2px; }
  .quote { font-family: var(--font-read); font-style: italic; }
  .meta { font-size: 0.82rem; color: var(--steel); display: flex; gap: 0.9rem; }
  .empty { padding: 1rem 1.1rem; color: var(--steel); max-width: 30rem; }
</style>
