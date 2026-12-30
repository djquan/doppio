<script lang="ts">
  import { fromStore } from 'svelte/store';
  import type { Document, Highlight } from '../api/types.ts';
  import { offer } from '../app/keyctx.ts';
  import { live } from '../app/live.svelte.ts';
  import { go, hrefFor, route } from '../app/router.ts';
  import { today } from '../app/today.svelte.ts';
  import { ago, plural, siteOf } from '../lib/format.ts';
  import { fromKindle } from '../lib/highlight.ts';
  import { DAILY, reviewDate, reviewOf, scheduledFor } from '../lib/review.ts';
  import { highlightsAndArticles } from '../replica/queries.ts';
  import { changeAndSay } from './change.ts';
  import HighlightEditor from './HighlightEditor.svelte';
  import Icon from './Icon.svelte';
  import ScreenHead from './ScreenHead.svelte';

  const at = fromStore(route);
  const day = today();
  /** A person who asked for more today gets the usual number again tomorrow. */
  let asked = $state.raw({ day: 0, goal: DAILY });
  const found = live(
    () => ({ start: day.start, goal: asked.day === day.start ? asked.goal : DAILY }),
    async (r, { start, goal }) => {
      let review = reviewOf([], start, goal);
      const { highlights, docs } = await highlightsAndArticles(r.db, (all) => {
        review = reviewOf(all, start, goal);
        return review.list;
      });
      return { review, highlights, docs };
    },
    { review: reviewOf([], 0), highlights: [] as Highlight[], docs: new Map<string, Document>() },
    (before, next) => before.start === next.start,
  );
  const review = $derived(found.value.review);

  /** One that was looked at already, while the person is back at it. */
  let backAt = $state<string | null>(null);
  const place = $derived.by(() => {
    const i = backAt === null ? -1 : review.list.findIndex((h) => h.id === backAt);
    return i >= 0 && i < review.done ? i : review.done;
  });
  const current = $derived(review.list[place]);
  const due = $derived(current && scheduledFor(current));
  let choice = $state<{ id: string; days: number } | null>(null);
  const days = $derived(choice && choice.id === current?.id ? choice.days : 0);
  const doc = $derived(current && found.value.docs.get(current.document_id));
  const source = $derived(doc && (fromKindle(doc) ? doc.author : siteOf(doc)));
  const href = $derived(current && hrefFor({ name: 'read', id: current.document_id, highlight: current.id }));

  /** The next one is on screen only a moment after this one was stored. */
  let storing = '';
  async function next() {
    if (!current) return;
    if (place < review.done) return goTo(place + 1);
    if (storing === `${day.start} ${current.id}`) return;
    const { id } = current;
    storing = `${day.start} ${id}`;
    const interval = days || undefined;
    if (!(await changeAndSay((m) => m.markReviewed(id, interval)))) storing = '';
  }
  function goTo(i: number) {
    if (i >= 0) backAt = i < review.done ? review.list[i]!.id : null;
  }
  const more = () => (asked = { day: day.start, goal: review.done + DAILY });

  let editing = $state<{ id: string; focusNote: boolean } | null>(null);
  const edited = $derived(editing && found.value.highlights.find((h) => h.id === editing!.id));
  const edit = (focusNote = false) => current && (editing = { id: current.id, focusNote });

  $effect(() =>
    offer('review', {
      next: () => void next(),
      back: () => goTo(place - 1),
      open: () => void (href && go(href)),
      edit: () => void edit(true),
    }),
  );
</script>

<ScreenHead title="Daily review" note={current ? `${place + 1} of ${review.list.length}` : ''} showSave={false} />

{#if current}
  <div class="wrap">
    <div class="steps" aria-hidden="true">
      {#each review.list as h, i (h.id)}<span class={[i < review.done && 'seen', i === place && 'here']}></span>{/each}
    </div>
    <article aria-live="polite" data-ink={current.color}>
      {#if current.quote}<blockquote>{current.quote}</blockquote>{/if}
      {#if current.note}<p class="note">{current.note}</p>{/if}
      <footer>
        <a class="from" {href} aria-current={at.current.name === 'read' && at.current.highlight === current.id ? 'true' : undefined}>{doc?.title ?? 'Untitled'}</a>
        <p class="meta">
          {#if source}<span>{source}</span>{/if}
          <span>Highlighted {ago(current.highlighted_at)}</span>
          {#each current.tags as t (t)}<a class="tag" href={hrefFor({ name: 'highlights', tag: t })}>{t}</a>{/each}
        </p>
      </footer>
    </article>
    {#if place >= review.done}
      <label class="interval">Show again
        <select class="input" value={String(days)} onchange={(e) => (choice = { id: current!.id, days: Number(e.currentTarget.value) })}>
          <option value="0">Regular rotation</option>
          <option value="1">Tomorrow</option>
          <option value="7">In 7 days</option>
          <option value="30">In 30 days</option>
        </select>
      </label>
    {:else if due}
      <p class="interval">Scheduled for {reviewDate(due)}</p>
    {/if}
    <div class="bar">
      <button type="button" class="btn quiet previous" aria-label="Previous" disabled={place === 0} onclick={() => goTo(place - 1)}><Icon name="back" size={20} /><span>Previous</span></button>
      <button type="button" class="btn quiet" onclick={() => edit()}><Icon name="note" size={20} />Edit</button>
      <button type="button" class="btn primary next" onclick={next}>{place === review.list.length - 1 ? 'Finish' : 'Next'}</button>
    </div>
  </div>
{:else if found.ready}
  <div class="empty" role="status">
    {#if review.done}
      <h2>That was today’s review</h2>
      <p>You looked at {plural(review.done, 'highlight')}. {review.more ? 'Others come up tomorrow.' : 'You have seen everything you kept.'}</p>
      {#if review.nextDue}<p>Next scheduled review on {reviewDate(review.nextDue)}.</p>{/if}
      <p class="after">
        {#if review.more}<button type="button" class="btn" onclick={more}>Review {Math.min(DAILY, review.more)} more</button>{/if}
        <button type="button" class="btn quiet" onclick={() => goTo(review.done - 1)}>Go back</button>
        <a class="btn quiet" href="#/highlights">All highlights</a>
      </p>
    {:else if review.nextDue}
      <h2>You’re caught up</h2>
      <p>Next scheduled review on {reviewDate(review.nextDue)}.</p>
      <p><a class="btn" href="#/highlights">All highlights</a></p>
    {:else}
      <p>There is nothing to review yet. Open an article, select a passage, and pick a color. Each day {DAILY} of your highlights come up here, the ones you have not seen for the longest first.</p>
      <p><a class="btn primary" href="#/inbox">Go to the inbox</a></p>
    {/if}
  </div>
{/if}

{#if edited}
  {#key edited.id}<HighlightEditor highlight={edited} anchor={null} focusNote={editing!.focusNote} onclose={() => (editing = null)} />{/key}
{/if}

<style>
  .wrap { padding: 0.4rem 1.1rem 0; max-width: 44rem; display: flex; flex-direction: column; min-height: calc(100dvh - var(--nav-h) - var(--safe-t) - var(--safe-b) - 4.4rem); }
  .steps { display: flex; gap: 0.3rem; margin-bottom: 1.6rem; }
  .steps span { flex: 1; height: 4px; border-radius: 2px; background: var(--rule); }
  .steps .seen { background: var(--steel); }
  .steps .here { background: var(--enamel); }
  article { display: grid; gap: 1.2rem; padding-left: 1.2rem; position: relative; margin-bottom: 1.6rem; }
  article::before { content: ''; position: absolute; left: 0; top: 0.3rem; bottom: 0.3rem; width: 5px; border-radius: 3px; background: var(--ink-solid); }
  blockquote { font-family: var(--font-read); font-size: 1.4rem; line-height: 1.5; }
  .note { white-space: pre-wrap; }
  .interval { display: flex; gap: 0.6rem; align-items: center; flex-wrap: wrap; color: var(--steel); font-size: 0.9rem; margin-bottom: 1.2rem; }
  .interval select { width: auto; min-height: 2.75rem; }
  .from { font-weight: 600; }
  .meta { display: flex; flex-wrap: wrap; align-items: center; gap: 0.2rem 0.9rem; font-size: 0.88rem; color: var(--steel); margin-top: 0.3rem; }
  .tag { text-decoration: none; background: var(--enamel-soft); padding: 0.1rem 0.55rem; border-radius: 1rem; }
  /* Under the thumb on a phone, and in the same spot for each highlight, however long it is. */
  .bar { position: sticky; bottom: calc(var(--nav-h) + var(--safe-b)); margin-top: auto; display: flex; align-items: center; gap: 0.3rem; padding: 0.7rem 0; background: var(--ground); border-top: 1px solid var(--rule); }
  .bar .btn { white-space: nowrap; }
  .next { margin-left: auto; min-width: 7rem; }
  @container side (max-width: 21.5rem) {
    .bar :global(svg) { display: none; }
    .next { min-width: 0; }
  }
  @container side (max-width: 17rem) {
    .bar .btn { padding-inline: 0.4rem; }
    .previous span { display: none; }
    .previous :global(svg) { display: block; }
  }
  .empty { padding: 1.5rem 1.1rem; max-width: 32rem; color: var(--steel); display: grid; gap: 1rem; }
  .empty h2 { color: var(--ink); font-size: 1.25rem; }
  .empty a { text-decoration: none; }
  .after { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  @media (min-height: 40rem) and (min-width: 60rem) {
    .wrap { min-height: 26rem; }
    blockquote { font-size: 1.55rem; }
  }
  @media (pointer: coarse) {
    .from { display: inline-block; position: relative; }
    .from::after, .tag::after { content: ''; position: absolute; inset: -0.6rem -0.3rem; }
    .tag { position: relative; }
  }
</style>
