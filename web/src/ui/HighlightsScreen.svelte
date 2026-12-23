<script lang="ts">
  import type { Document, Highlight } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { fromStore } from 'svelte/store';
  import { hrefFor, route } from '../app/router.ts';
  import { toast } from '../app/toasts.ts';
  import { age, plural, siteOf } from '../lib/format.ts';
  import { asText, byPlace, locationOf } from '../lib/highlight.ts';
  import { allHighlights, allTags, findDocuments } from '../replica/queries.ts';
  import ScreenHead from './ScreenHead.svelte';

  let { tag }: { tag?: string } = $props();

  /** What is open beside the highlights. */
  const at = fromStore(route);
  const open = $derived(at.current.name === 'read' ? hrefFor(at.current) : '');

  const all = live(() => 0, (r) => allHighlights(r.db), [] as Highlight[]);
  const tags = live(() => 0, (r) => allTags(r.db), [] as string[]);
  const filtered = $derived(tag ? all.value.filter((h) => h.tags.includes(tag)) : all.value);
  const docIds = $derived([...new Set(filtered.map((h) => h.document_id))]);
  const docs = live(() => docIds.join(','), (r) => findDocuments(r.db, docIds), [] as Document[]);

  const groups = $derived.by(() => {
    const byDoc = new Map<string, Highlight[]>();
    for (const h of filtered) byDoc.set(h.document_id, [...(byDoc.get(h.document_id) ?? []), h]);
    const byId = new Map(docs.value.map((d) => [d.id, d]));
    return [...byDoc.entries()].map(([id, hs]) => ({
      doc: byId.get(id),
      id,
      items: hs.sort(byPlace),
      latest: Math.max(...hs.map((h) => h.highlighted_at)),
    })).sort((a, b) => b.latest - a.latest);
  });

  async function copy(h: Highlight) {
    try {
      await navigator.clipboard.writeText(asText(h));
      toast('Copied.');
    } catch {
      toast('Could not copy. Select the text and copy it by hand.');
    }
  }
</script>

<ScreenHead title="Highlights" note={all.ready ? plural(filtered.length, 'highlight') : ''} showSave={false} />

{#if tags.value.length}
  <nav class="filters" aria-label="Filter by tag">
    <a href="#/highlights" aria-current={!tag ? 'true' : undefined}>All</a>
    {#each tags.value as t (t)}
      <a href={`#/highlights?tag=${encodeURIComponent(t)}`} aria-current={tag === t ? 'true' : undefined}>{t}</a>
    {/each}
  </nav>
{/if}

<div class="wrap">
  {#each groups as g (g.id)}
    <section class="doc">
      <header class={[g.doc?.kind === 'book' && 'book']}>
        {#if g.doc?.kind === 'book' && g.doc.image_url}<img class="cover" src={g.doc.image_url} alt="" loading="lazy" decoding="async" onerror={(e) => e.currentTarget.remove()} />{/if}
        <h2><a href={`#/read/${g.id}`}>{g.doc?.title ?? 'Untitled'}</a></h2>
        <p class="meta">{g.doc ? (g.doc.kind === 'book' ? g.doc.author : siteOf(g.doc)) : ''}</p>
      </header>
      <ul>
        {#each g.items as h (h.id)}
          {const href = $derived(hrefFor({ name: 'read', id: g.id, highlight: h.id }))}
          <li data-ink={h.color} class={[href === open && 'open']}>
            <a class="quote" {href} aria-current={href === open ? 'true' : undefined}>{h.quote || h.note}</a>
            {#if h.quote && h.note}<p class="note">{h.note}</p>{/if}
            <p class="foot">
              <span class="num">{locationOf(h) || age(h.highlighted_at)}</span>
              {#each h.tags as t (t)}<a class="tag" href={`#/highlights?tag=${encodeURIComponent(t)}`}>{t}</a>{/each}
              <button type="button" class="btn quiet small" onclick={() => copy(h)}>Copy</button>
            </p>
          </li>
        {/each}
      </ul>
    </section>
  {:else}
    {#if all.ready}
      <div class="empty">
        {#if tag}
          <p>No highlights are tagged {tag}.</p>
          <p><a class="btn" href="#/highlights">Show all highlights</a></p>
        {:else}
          <p>No highlights yet. Open an article, select a passage, and pick a color. What you keep collects here, and in the margin of the article. The Chrome extension can bring your highlights from Kindle.</p>
          <p><a class="btn primary" href="#/inbox">Go to the inbox</a></p>
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .filters { display: flex; gap: 0.4rem; padding: 0.3rem 1.1rem 1.2rem; overflow-x: auto; scrollbar-width: none; }
  .filters a { flex: none; text-decoration: none; padding: 0 0.85rem; min-height: 2.25rem; display: inline-flex; align-items: center; border-radius: 1.2rem; border: 1px solid var(--rule); font-size: 0.9rem; }
  .filters a[aria-current='true'] { background: var(--enamel); color: var(--on-enamel); border-color: var(--enamel); font-weight: 600; }
  .wrap { padding: 0.4rem 1.1rem 0; }
  .doc { margin-bottom: 2.2rem; }
  header { padding-bottom: 0.4rem; border-bottom: 2px solid var(--ink); margin-bottom: 0.4rem; }
  /* With room to spare, the article stands beside what was kept from it. */
  @container side (min-width: 52rem) {
    .doc { display: grid; grid-template-columns: clamp(14rem, 24cqi, 22rem) minmax(0, 1fr); column-gap: 2.2rem; border-top: 2px solid var(--ink); }
    header { position: sticky; top: 5rem; align-self: start; border: 0; padding-top: 0.8rem; }
    ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(24rem, 100%), 1fr)); column-gap: 2rem; align-items: start; }
  }
  .book:has(.cover) { display: grid; grid-template-columns: 3.2rem minmax(0, 1fr); grid-template-rows: auto 1fr; column-gap: 0.9rem; }
  .cover { grid-row: 1 / span 2; width: 100%; border-radius: 0.2rem; }
  h2 { font-size: 1.1rem; line-height: 1.3; letter-spacing: -0.005em; }
  h2 a { text-decoration: none; }
  h2 a:hover { text-decoration: underline; }
  .meta { font-size: 0.85rem; color: var(--steel); }
  li { position: relative; padding: 0.7rem 0 0.7rem 1rem; border-bottom: 1px solid var(--rule); display: grid; gap: 0.35rem; }
  .open { background: var(--enamel-soft); }
  li::before { content: ''; position: absolute; left: 0; top: 0.8rem; bottom: 0.8rem; width: 4px; border-radius: 2px; background: var(--ink-solid); }
  .quote { font-family: var(--font-read); font-size: 1.05rem; line-height: 1.55; text-decoration: none; }
  .quote:hover { text-decoration: underline; text-decoration-color: var(--ink-solid); text-decoration-thickness: 2px; }
  .note { font-size: 0.95rem; color: var(--steel); white-space: pre-wrap; }
  .foot { display: flex; gap: 0.7rem; align-items: center; font-size: 0.82rem; color: var(--steel); flex-wrap: wrap; }
  .tag { text-decoration: none; background: var(--enamel-soft); padding: 0.1rem 0.55rem; border-radius: 1rem; }
  .foot .btn { margin-left: auto; }
  .empty { padding: 1.5rem 0; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .empty a { text-decoration: none; justify-self: start; }
</style>
