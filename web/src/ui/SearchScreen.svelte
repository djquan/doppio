<script lang="ts" module>
  import type { SearchHit } from '../api/types.ts';

  /** Back from an article, the results are on screen at once. */
  let last: { user: string; q: string; hits: SearchHit[]; mode: 'online' | 'waiting' | 'offline' } | null = null;

  /** Milliseconds the server has before this device's own results are shown. */
  const PATIENCE = 1000;
</script>

<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { settle } from '../api/client.ts';
  import { live } from '../app/live.svelte.ts';
  import { layout } from '../app/layout.svelte.ts';
  import { fromStore } from 'svelte/store';
  import { go, hrefFor, route } from '../app/router.ts';
  import { app } from '../app/session.svelte.ts';
  import { age, siteOf } from '../lib/format.ts';
  import { fromKindle } from '../lib/highlight.ts';
  import { scanLocal } from '../lib/search.ts';
  import { batches, findDocuments } from '../replica/queries.ts';
  import { deleted } from './triage.ts';
  import ScreenHead from './ScreenHead.svelte';

  let { q = '' }: { q?: string } = $props();

  // svelte-ignore state_referenced_locally
  let text = $state(q);
  // svelte-ignore state_referenced_locally
  const known = last?.q === q && last.user === app.user?.id ? last : null;
  let hits = $state.raw<SearchHit[]>(known?.hits ?? []);
  let mode = $state<'idle' | 'online' | 'waiting' | 'offline'>(known?.mode ?? 'idle');
  let searching = $state(false);
  /** The words that what is on screen was found with. */
  // svelte-ignore state_referenced_locally
  let foundWith = $state(known?.q ?? '');
  let input = $state<HTMLInputElement>();
  let turn = 0;
  /** The address this screen last went by. Another one is a step in the history. */
  // svelte-ignore state_referenced_locally
  let asked = q;
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** What is open beside the results. */
  const at = fromStore(route);
  const open = $derived(at.current.name === 'read' ? hrefFor(at.current) : '');
  const link = (href: string) => ({ href, 'aria-current': href === open ? ('true' as const) : undefined });

  const removed = fromStore(deleted);
  /** The server may not know of a deletion yet. A highlight from elsewhere can bring an article back. */
  const gone = live(
    () => removed.current,
    async (r, ids) => {
      const back = new Set((await findDocuments(r.db, [...ids])).flatMap((d) => (d ? [d.id] : [])));
      return new Set([...ids].filter((id) => !back.has(id)));
    },
    new Set<string>(),
  );
  const shown = $derived(hits.filter((h) => !gone.value.has(h.type === 'document' ? h.document.id : h.highlight.document_id)));

  const idOf = (h: SearchHit) => (h.type === 'document' ? h.document.id : h.highlight.id);

  async function run(query: string) {
    const mine = ++turn;
    if (!query.trim()) {
      hits = [];
      mode = 'idle';
      searching = false;
      return;
    }
    const show = (found: SearchHit[], from: Exclude<typeof mode, 'idle'>) => {
      const focused = document.activeElement?.closest('.hits a')?.getAttribute('href');
      hits = [...new Map(found.map((h) => [idOf(h), h])).values()];
      mode = from;
      foundWith = query;
      // A row that moves loses the focus.
      if (focused) void tick().then(() => {
        if (document.activeElement === document.body) document.querySelector<HTMLElement>(`.hits a[href="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
      });
      last = { user: app.user!.id, q: query, hits, mode };
    };
    const replica = app.replica!;
    const current = () => mine === turn && searching && replica.open;
    let stored: Promise<SearchHit[]> | undefined;
    const showStored = async (from: 'waiting' | 'offline') => {
      stored ??= scanLocal(batches(replica.db, 'documents', current), batches(replica.db, 'highlights', current), query);
      const found = await stored;
      if (current()) show(found, from);
    };
    searching = true;
    const slow = setTimeout(() => {
      if (mine === turn) void showStored('waiting');
    }, PATIENCE);
    const res = await settle<{ hits: SearchHit[] }>(app.engine!.api.GET('/api/v1/search', { params: { query: { q: query, limit: 30 } } }));
    clearTimeout(slow);
    if (mine !== turn) return;
    if (res.ok) show(res.data.hits, 'online');
    else await showStored('offline');
    if (mine === turn) searching = false;
  }

  function submit(event?: SubmitEvent) {
    event?.preventDefault();
    clearTimeout(timer);
    asked = text;
    go(hrefFor({ name: 'search', q: text }), { replace: true });
    void run(text);
  }

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(submit, 200);
  }

  $effect(() => {
    if (q === asked) return;
    clearTimeout(timer);
    asked = text = q;
    void run(q);
  });

  onMount(() => {
    if (!open && (!q || !layout.touch)) input?.focus({ preventScroll: true });
    if (q) void run(q);
    return () => {
      clearTimeout(timer);
      turn += 1;
    };
  });
</script>

<ScreenHead title="Search" showSave={false} />

<form class="bar" role="search" onsubmit={submit}>
  <label class="sr" for="search-q">Search articles and highlights</label>
  <input id="search-q" class="input" type="search" placeholder="Search articles and highlights" bind:value={text} bind:this={input} oninput={onInput} autocomplete="off" enterkeyhint="search" />
</form>

{#if mode === 'offline'}
  <p class="offline" role="status">You are offline, so this only looks at titles, excerpts and highlights stored on this device.</p>
{:else if mode === 'waiting'}
  <p class="offline" role="status">The server has not answered yet. Until it does, this only looks at titles, excerpts and highlights stored on this device.</p>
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
{:else if mode === 'idle' && !searching}
  <p class="empty">Type a few words. Every word has to match, and the last one can be a start of a word.</p>
{/if}

<style>
  .bar { padding: 0.4rem 1.1rem 0.8rem; max-width: 46rem; }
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
