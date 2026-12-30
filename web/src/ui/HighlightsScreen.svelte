<script lang="ts" module>
  const PAGE = 60;
  /** How many highlights were drawn at each place in the history, for the way back. */
  const drawnAt = new Map<string, number>();
</script>

<script lang="ts">
  import type { Document, Highlight } from '../api/types.ts';
  import { live } from '../app/live.svelte.ts';
  import { fromStore } from 'svelte/store';
  import { go, hrefFor, route, spot } from '../app/router.ts';
  import { today } from '../app/today.svelte.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import type { Db } from '../replica/db.ts';
  import { age, plural, siteOf } from '../lib/format.ts';
  import { asText, byPlace, fromKindle, locationOf } from '../lib/highlight.ts';
  import { reviewDate, reviewOf } from '../lib/review.ts';
  import { highlightView, sharedTags } from '../replica/highlight-view.ts';
  import { describeHighlights, type HighlightFilter } from '../lib/highlight-filters.ts';
  import { same } from '../lib/same.ts';
  import FilterHighlights from './FilterHighlights.svelte';
  import RelatedHighlights from './RelatedHighlights.svelte';
  import ScreenHead from './ScreenHead.svelte';
  import Icon from './Icon.svelte';
  import ExportHighlights from './ExportHighlights.svelte';

  let { filter }: { filter: HighlightFilter } = $props();
  const tag = $derived(filter.tag);
  const summary = $derived(describeHighlights(filter));
  const tagged = (tag?: string) => hrefFor({ name: 'highlights', ...filter, tag });

  /** What is open beside the highlights. */
  const at = fromStore(route);
  const open = $derived(at.current.name === 'read' ? hrefFor(at.current) : '');

  let limit = $state(PAGE);
  // Read ahead in growing batches so scrolling doesn't reread every highlight for each page.
  const capacity = $derived(filter.publication ? Infinity : PAGE * 2 ** Math.ceil(Math.log2(limit / PAGE)));
  const day = today();
  const found = live(
    () => ({ filter, capacity, start: day.start }),
    (r, key) => highlightView(r.db, key.filter, key.capacity, key.start),
    { highlights: [] as Highlight[], filtered: [] as Highlight[], docs: new Map<string, Document>(), capacity: 0 },
    (before, next) => before.start === next.start && same(before.filter, next.filter),
  );
  const review = $derived(reviewOf(found.value.highlights, day.start));
  const due = $derived(review.list.length - review.done);
  const tags = $derived([...new Set(found.value.highlights.flatMap((h) => h.tags))].sort((a, b) => a.localeCompare(b)));
  const filtered = $derived(found.value.filtered);
  const shared = $derived(sharedTags(found.value.highlights));
  let related = $state.raw<{ id: string; from: DOMRect }>();

  /** Newest article group first, then passages in reading order inside it. */
  function group(marks: Highlight[], docs: Map<string, Document>, room: number) {
    const byDoc = new Map<string, Highlight[]>();
    for (const h of marks) {
      const group = byDoc.get(h.document_id);
      if (group) group.push(h);
      else if (byDoc.size < room) byDoc.set(h.document_id, [h]);
    }
    const groups = [];
    for (const [id, hs] of byDoc) {
      if (room <= 0) break;
      const items = hs.sort(byPlace).slice(0, room);
      room -= items.length;
      groups.push({ doc: docs.get(id), id, items });
    }
    return groups;
  }

  const drawn = $derived(group(filtered, found.value.docs, Math.min(limit, found.value.capacity)));
  // While an article is open beside it, the screen has no place of its own in the history.
  $effect.pre(() => {
    if (at.current.name !== 'highlights') return;
    const { name, again } = spot();
    limit = Math.max(limit, (again && drawnAt.get(name)) || 0);
    drawnAt.set(name, limit);
  });

  let end = $state<HTMLElement>();
  $effect(() => {
    if (limit > found.value.capacity || limit >= filtered.length) return;
    // Beside an article the screen scrolls by itself. A new observer also tells when the end is still near.
    const more = new IntersectionObserver((seen) => seen.some((s) => s.isIntersecting) && (limit += PAGE), { root: open ? end!.closest('[data-pane]') : null, rootMargin: '1200px' });
    more.observe(end!);
    return () => more.disconnect();
  });

  let exporting = $state.raw<DOMRect | null>(null);

  async function forExport(db: Db) {
    const { filtered, docs } = await highlightView(db, filter, Infinity, day.start);
    return group(filtered, docs, Infinity);
  }

  async function copy(h: Highlight) {
    try {
      await navigator.clipboard.writeText(asText(h));
      toast('Copied.');
    } catch {
      toast('Could not copy. Select the text and copy it by hand.');
    }
  }
</script>

<ScreenHead title="Highlights" note={found.ready ? plural(filtered.length, 'highlight') : ''} showSave={false}>
  {#if review.list.length}
    <a class={['btn small review', due ? 'primary' : 'quiet']} href="#/review">{due ? `Review ${due} today` : 'Reviewed today'}</a>
  {:else if review.nextDue}
    <a class="btn small quiet review" href="#/review">Review on {reviewDate(review.nextDue)}</a>
  {/if}
  {#if found.ready && (summary || found.value.highlights.length)}<FilterHighlights {filter} />{/if}
  {#if filtered.length && app.status.ready}
    <button type="button" class="btn quiet small" aria-label="Export highlights" title="Export highlights" aria-haspopup="dialog" onclick={(event) => {
      exporting = event.currentTarget.getBoundingClientRect();
    }}><Icon name="download" size={20} /><span class="word">Export</span></button>
  {/if}
</ScreenHead>

{#if exporting && filtered.length && app.status.ready}
  {#key tagged(tag)}
    <ExportHighlights from={exporting} count={filtered.length} {tag} {summary} read={forExport} onclose={() => (exporting = null)} />
  {/key}
{/if}

{#if related}
  <RelatedHighlights {...related} onclose={() => (related = undefined)} />
{/if}

{#if summary}
  <div class="summary">
    <span>{summary}</span>
    <button type="button" class="btn quiet small" onclick={() => go(hrefFor({ name: 'highlights', tag }))}>Clear filters</button>
  </div>
{/if}

{#if tags.length}
  <nav class="filters" aria-label="Filter by tag">
    <a href={tagged()} aria-current={!tag ? 'true' : undefined}>All</a>
    {#each tags as t (t)}
      <a href={tagged(t)} aria-current={tag === t ? 'true' : undefined}>{t}</a>
    {/each}
  </nav>
{/if}

<div class="wrap">
  {#each drawn as g (g.id)}
    <section class="doc">
      <header class={[fromKindle(g.doc) && 'book']}>
        {#if g.doc?.image_url && fromKindle(g.doc)}<img class="cover" src={g.doc.image_url} alt="" loading="lazy" decoding="async" onerror={(e) => e.currentTarget.remove()} />{/if}
        <h2><a href={`#/read/${g.id}`}>{g.doc?.title ?? 'Untitled'}</a></h2>
        <p class="meta">{g.doc ? (fromKindle(g.doc) ? g.doc.author : siteOf(g.doc)) : ''}</p>
      </header>
      <ul>
        {#each g.items as h (h.id)}
          {const href = $derived(hrefFor({ name: 'read', id: g.id, highlight: h.id }))}
          <li data-ink={h.color} class={[href === open && 'open']}>
            <a class="quote" {href} aria-current={href === open ? 'true' : undefined}>{h.quote || h.note}</a>
            {#if h.quote && h.note}<p class="note">{h.note}</p>{/if}
            <p class="foot">
              <span class="num">{locationOf(h) || age(h.highlighted_at)}</span>
              {#each h.tags as t (t)}<a class="tag" href={tagged(t)}>{t}</a>{/each}
              {#if h.tags.some((t) => shared.has(t))}
                <button type="button" class="btn quiet small" aria-label="Related highlights" aria-haspopup="dialog"
                  onclick={(event) => (related = { id: h.id, from: event.currentTarget.getBoundingClientRect() })}>Related</button>
              {/if}
              <button type="button" class="btn quiet small" onclick={() => copy(h)}>Copy</button>
            </p>
          </li>
        {/each}
      </ul>
    </section>
  {:else}
    {#if found.ready}
      <div class="empty">
        {#if summary}
          <p>No highlights match these filters.</p>
        {:else if tag}
          <p>No highlights are tagged {tag}.</p>
          <p><a class="btn" href="#/highlights">Show all highlights</a></p>
        {:else}
          <p>No highlights yet. Open an article, select a passage, and pick a color. What you keep collects here, and in the margin of the article. The Chrome extension can bring your highlights from Kindle.</p>
          <p><a class="btn primary" href="#/inbox">Go to the inbox</a></p>
        {/if}
      </div>
    {/if}
  {/each}
  <div bind:this={end}></div>
</div>

<style>
  .summary { display: flex; align-items: center; justify-content: space-between; background: var(--enamel-soft); color: var(--enamel); padding: 0.25rem 0.55rem 0.25rem 1.1rem; gap: 0.5rem; margin-bottom: 0.4rem; }
  .summary span { font-size: 0.88rem; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .summary button { flex: none; }
  .review { text-decoration: none; }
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
  .foot .btn:first-of-type { margin-left: auto; }
  @media (pointer: coarse) {
    .filters a { min-height: 2.75rem; border-radius: 1.4rem; }
    h2 a { display: block; position: relative; z-index: 1; padding-block: 0.7rem; margin-block: -0.7rem; }
    .quote::after { content: ''; position: absolute; inset: 0; }
    .tag, .foot .btn { position: relative; }
    .tag::after { content: ''; position: absolute; inset: -0.7rem -0.3rem; }
  }
  .empty { padding: 1.5rem 0; max-width: 30rem; color: var(--steel); display: grid; gap: 1rem; }
  .empty a { text-decoration: none; justify-self: start; }
</style>
