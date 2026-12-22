<script lang="ts">
  import type { Document, Subscription } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { plural } from '../lib/format.ts';
  import { allSubscriptions, listByLocation } from '../replica/queries.ts';
  import DocRow from './DocRow.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import { frozenDocs } from './frozenDocs.svelte.ts';
  import { listFocus } from './listFocus.svelte.ts';

  let { sub }: { sub?: string } = $props();

  const SHOWN = 8;

  // Unseen first, then newest. The order is frozen when the screen opens.
  const members = live(() => 0, async (r) => (await listByLocation(r.db, 'feed')).sort((a, b) => Number(a.seen) - Number(b.seen)), [] as Document[]);
  const subs = live(() => 0, (r) => allSubscriptions(r.db), [] as Subscription[]);
  const frozen = frozenDocs(members, () => 0);

  const rows = $derived(frozen.rows.filter((d) => !sub || d.subscription_id === sub));
  const here = $derived(rows.filter((d) => d.location === 'feed'));
  let expanded = $state(new Set<string>());

  interface Group { sub: Subscription | null; docs: Document[]; unseen: number }
  interface Folder { name: string | null; groups: Group[]; unseen: number }

  const folders = $derived.by<Folder[]>(() => {
    const bySub = new Map<string, Document[]>();
    const orphans: Document[] = [];
    for (const d of rows) {
      if (d.subscription_id) (bySub.get(d.subscription_id) ?? bySub.set(d.subscription_id, []).get(d.subscription_id)!).push(d);
      else orphans.push(d);
    }
    const groups: Group[] = subs.value
      .filter((s) => !sub || s.id === sub)
      .map((s) => ({ sub: s, docs: bySub.get(s.id) ?? [], unseen: 0 }))
      .filter((g) => g.docs.length > 0 || sub)
      .sort((a, b) => a.sub!.title.localeCompare(b.sub!.title));
    if (orphans.length) groups.push({ sub: null, docs: orphans, unseen: 0 });
    for (const g of groups) g.unseen = g.docs.filter((d) => d.location === 'feed' && !d.seen).length;
    const by = new Map<string | null, Group[]>();
    for (const g of groups) {
      const key = g.sub?.folder ?? null;
      by.set(key, [...(by.get(key) ?? []), g]);
    }
    return [...by.entries()]
      .sort(([a], [b]) => (a === null ? 1 : b === null ? -1 : a.localeCompare(b)))
      .map(([name, gs]) => ({ name, groups: gs, unseen: gs.reduce((n, g) => n + g.unseen, 0) }));
  });

  const hasFolders = $derived(folders.some((f) => f.name !== null));
  const unseenAll = $derived(here.filter((d) => !d.seen).length);
  // svelte-ignore state_referenced_locally
  const keys = listFocus('feed', () => here.filter((d) => folders.some((f) => f.groups.some((g) => g.docs.includes(d) && (expanded.has(g.sub?.id ?? '') || g.docs.indexOf(d) < SHOWN)))), () => rows);

  function markRead(docs: Document[]) {
    const ids = docs.filter((d) => d.location === 'feed' && !d.seen).map((d) => d.id);
    if (!ids.length) return;
    void app.mutations?.setSeen(ids, true);
    toast(`Marked ${plural(ids.length, 'item')} as read.`, { label: 'Undo', run: () => void app.mutations?.setSeen(ids, false) });
  }

  function expand(id: string) {
    expanded = new Set([...expanded, id]);
  }
  const title = $derived(sub ? (subs.value.find((s) => s.id === sub)?.title ?? 'Feed') : 'Feed');
</script>

<ScreenHead title={title} note={unseenAll ? `${unseenAll} unread` : ''}>
  {#if unseenAll > 0}
    <button type="button" class="btn quiet small" onclick={() => markRead(here)}>Mark all as read</button>
  {/if}
</ScreenHead>

{#if frozen.incoming > 0}
  <button type="button" class="incoming" onclick={() => frozen.refresh()}>{plural(frozen.incoming, 'new item')}. Show</button>
{/if}

{#if sub}<p class="crumb"><a href="#/feed">All feeds</a></p>{/if}

{#each folders as folder (folder.name ?? '')}
  <section class="folder">
    {#if hasFolders}
      <header class="fh">
        <h2>{folder.name ?? 'No folder'}</h2>
        {#if folder.unseen}<span class="n num">{folder.unseen} unread</span>{/if}
      </header>
    {/if}
    {#each folder.groups as g (g.sub?.id ?? 'other')}
      <section class="group" aria-label={g.sub?.title ?? 'Other'}>
        <header class="gh">
          <h3>{#if g.sub}<a href={`#/feed/${g.sub.id}`}>{g.sub.title}</a>{:else}Other{/if}</h3>
          {#if g.unseen}<span class="n num">{g.unseen}</span>{/if}
          {#if g.unseen}
            <button type="button" class="btn quiet small mark" onclick={() => markRead(g.docs)}>Mark as read</button>
          {/if}
        </header>
        {#if g.sub?.problem}<p class="problem">This feed has a problem: {g.sub.problem}</p>{/if}
        {#if g.docs.length}
          <ul>
            {#each sub || expanded.has(g.sub?.id ?? '') ? g.docs : g.docs.slice(0, SHOWN) as doc (doc.id)}
              <DocRow {doc} place="feed" focused={doc.id === keys.focusedId} onmove={(id, to) => keys.relocate(id, to)} onundo={(id) => void app.mutations?.moveDocument(id, 'feed')} onfocus={(id) => keys.focus(id)} />
            {/each}
          </ul>
          {#if !sub && !expanded.has(g.sub?.id ?? '') && g.docs.length > SHOWN}
            <button type="button" class="more" onclick={() => expand(g.sub?.id ?? '')}>Show {g.docs.length - SHOWN} more from {g.sub?.title ?? 'here'}</button>
          {/if}
        {:else}
          <p class="hint quiet">Nothing new. Doppio checks about every 30 minutes.</p>
        {/if}
      </section>
    {/each}
  </section>
{:else}
  {#if members.ready}
    <div class="empty">
      {#if subs.value.length === 0}
        <p>You are not following any feeds yet. Add a site or a feed address in Settings, or import an OPML file from another reader.</p>
        <p><a class="btn primary" href="#/settings/feeds">Add a feed</a></p>
      {:else}
        <p>Nothing new in your feeds. Doppio checks about every 30 minutes.</p>
      {/if}
    </div>
  {/if}
{/each}

<style>
  .folder { max-width: 64rem; margin-bottom: 1.2rem; }
  .fh { display: flex; align-items: baseline; gap: 0.7rem; padding: 0.9rem 1.1rem 0.2rem; }
  .fh h2 { font-size: 0.95rem; font-weight: 700; color: var(--steel); }
  .group { margin-bottom: 0.6rem; }
  .gh { display: flex; align-items: center; gap: 0.7rem; padding: 0.5rem 0.5rem 0.2rem 1.1rem; border-bottom: 2px solid var(--ink); }
  .gh h3 { font-size: 1.05rem; font-weight: 700; letter-spacing: -0.005em; }
  .gh h3 a { text-decoration: none; }
  .gh h3 a:hover { text-decoration: underline; }
  .n { font-size: 0.85rem; color: var(--steel); }
  .mark { margin-left: auto; }
  .more { display: block; width: 100%; text-align: left; padding: 0.7rem 1.1rem; min-height: 2.75rem; color: var(--steel); font-weight: 560; border-bottom: 1px solid var(--rule); }
  .more:hover { color: var(--ink); background: var(--enamel-soft); }
  .problem { margin: 0.5rem 1.1rem; }
  .quiet { padding: 0.6rem 1.1rem; }
  .crumb { padding: 0 1.1rem 0.5rem; font-size: 0.9rem; }
  .empty { padding: 2.5rem 1.1rem; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .empty a { text-decoration: none; justify-self: start; }
  .incoming { display: block; width: 100%; padding: 0.6rem 1.1rem; text-align: left; background: var(--enamel); color: var(--on-enamel); font-weight: 600; min-height: 2.75rem; }
</style>
