<script lang="ts">
  import type { Document, Location } from '../api/types.ts';
  import { age } from '../lib/format.ts';
  import { inProgress } from '../lib/filters.ts';
  import type { Story } from '../lib/stories.ts';
  import Icon, { type IconName } from './Icon.svelte';
  import { swipe } from './swipe.ts';

  interface Props {
    doc: Document;
    origin: string;
    story?: Story;
    focused: boolean;
    /** This article is open beside the list. */
    current: boolean;
    onmove: (to: Location) => void;
    onseen: () => void;
    onmenu: (from: DOMRect) => void;
    onpoint: () => void;
    onfocus: () => void;
  }
  let { doc, origin, story, focused, current, onmove, onseen, onmenu, onpoint, onfocus }: Props = $props();

  interface Action { icon: IconName; label: string; key: string; run: () => void }
  const later: Action = { icon: 'later', label: 'Read later', key: 'L', run: () => onmove('later') };
  const inbox: Action = { icon: 'inbox', label: 'Move to inbox', key: 'I', run: () => onmove('inbox') };
  const archive: Action = { icon: 'archive', label: 'Archive', key: 'E', run: () => onmove('archive') };
  const mark: Action = $derived({ icon: doc.seen ? 'unseen' : 'check', label: doc.seen ? 'Mark as unseen' : 'Mark as seen', key: 'M', run: onseen });

  /** A swipe to the left does the first, a swipe to the right the second. */
  const actions = $derived(
    { inbox: [archive, later], later: [archive, inbox], archive: [inbox, later], feed: [mark, later, archive] }[doc.location],
  );

  const partial = $derived(inProgress(doc));

  let missing = $state(false);

  const ENOUGH = 84;
  let dx = $state(0);
  const pulled = $derived(dx < 0 ? actions[0] : dx > 0 ? actions[1] : undefined);
  const swiping = swipe({
    move: (by) => (dx = by),
    end(by) {
      const action = Math.abs(by) >= ENOUGH ? pulled : undefined;
      dx = 0;
      action?.run();
    },
  });
</script>

<li class={['row', !doc.seen && 'unseen', focused && 'focused', current && 'current']} data-id={doc.id} onpointermove={(e) => e.pointerType === 'mouse' && (e.movementX || e.movementY) && !focused && onpoint()} {@attach swiping}>
  {#if pulled}
    <span class={['under', dx < 0 ? 'left' : 'right', Math.abs(dx) >= ENOUGH && 'enough']} aria-hidden="true"><Icon name={pulled.icon} />{pulled.label}</span>
  {/if}
  <div class="face" style:transform={dx ? `translateX(${dx}px)` : null}>
    <a class="open" href={`#/read/${doc.id}`} aria-current={current ? 'true' : undefined} {onfocus}>
      {#if !doc.seen}<span class="sr">Unseen. </span>{/if}
      {#if story}<span class="story"><span class="sr">Matching headline, </span>{story.number} of {story.articles.length} feeds</span>{/if}
      <span class="title">{doc.title}</span>
      {#if doc.excerpt}<span class="excerpt">{doc.excerpt}</span>{/if}
    </a>
    <span class="meta">
      {#if origin}<span class="site">{origin}</span>{/if}
      {#if doc.content_state === 'pending'}<span class="state">Fetching</span>{/if}
      <span class="when num">{age(doc.sort_at)}</span>
    </span>
    {#if doc.image_url && !missing}<img class={['thumb', doc.kind !== 'article' && 'cover']} src={doc.image_url} alt="" loading="lazy" decoding="async" onerror={() => (missing = true)} />{/if}
    <span class="acts">
      {#each actions as a (a.key)}
        <button type="button" class="act" aria-label={a.label} title={`${a.label} (${a.key})`} onclick={a.run}><Icon name={a.icon} size={20} /></button>
      {/each}
      <button type="button" class="act" aria-label="More actions" aria-haspopup="dialog" title="More actions" onclick={(e) => onmenu(e.currentTarget.getBoundingClientRect())}><Icon name="more" size={20} /></button>
    </span>
    {#if partial}<span class="progress" aria-hidden="true"><i style:width="{Math.round(doc.progress * 100)}%"></i></span>{/if}
  </div>
</li>

<style>
  .row { position: relative; overflow: hidden; border-bottom: 1px solid var(--rule); touch-action: pan-y; scroll-margin: 8rem 0 6rem; }
  .face { position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto auto; grid-template-areas: 'open open thumb' 'meta acts thumb'; align-items: center; column-gap: 0.7rem; padding: 0.7rem 0.9rem 0.7rem 1.1rem; background: var(--ground); }
  .unseen .face::before { content: ''; position: absolute; left: 0.4rem; top: 1.15rem; width: 0.4rem; height: 0.4rem; background: var(--enamel); border-radius: 1px; }
  .under { position: absolute; inset: 0; display: flex; align-items: center; gap: 0.6rem; padding: 0 1.2rem; font-weight: 600; background: var(--enamel-soft); color: var(--steel); }
  .under.left { justify-content: end; }
  .under.enough { background: var(--enamel); color: var(--on-enamel); }
  .open { grid-area: open; text-decoration: none; min-width: 0; line-height: 1.3; }
  .open::after { content: ''; position: absolute; inset: 0; }
  .title { display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; font-weight: 450; color: var(--steel); }
  .unseen .title { font-weight: 620; color: var(--ink); }
  .story { display: block; font-size: 0.8rem; color: var(--enamel); font-weight: 560; margin-bottom: 0.15rem; }
  .excerpt { display: none; }
  .meta { grid-area: meta; display: flex; gap: 0.8rem; font-size: 0.82rem; color: var(--steel); min-width: 0; padding-top: 0.2rem; }
  .site { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .when, .state { flex: none; }
  .thumb { grid-area: thumb; align-self: start; width: 4.25rem; height: 4.25rem; object-fit: cover; border-radius: 0.35rem; background: var(--surface); }
  .cover { object-position: top; }
  .row:not(.unseen) .thumb { opacity: 0.72; }
  .acts { grid-area: acts; display: flex; position: relative; z-index: 1; margin-block: -0.6rem; }
  @media (hover: none) { .face:not(:has(.thumb)) .acts { margin-right: -1.3rem; } }
  .act { display: grid; place-items: center; width: 2.75rem; height: 2.75rem; color: var(--steel); border-radius: 0.45rem; }
  .act:hover { background: var(--rule); color: var(--ink); }
  /* A narrow row has room for the first action. The others are in the menu, and under a swipe. */
  .act:not(:first-child, :last-child) { display: none; }
  .progress { position: absolute; left: 0; right: 0; bottom: 0; height: 2px; }
  .progress i { display: block; height: 100%; background: var(--enamel); opacity: 0.6; }
  .current .face { background: var(--enamel-soft); box-shadow: inset 3px 0 0 var(--enamel); }
  .current .title { color: var(--ink); }

  @container side (max-width: 21rem) {
    .face { column-gap: 0.45rem; }
    .meta { gap: 0.6rem; }
    .thumb { width: 3.6rem; height: 3.6rem; }
    .act { width: 2.5rem; }
  }

  /* On a phone the finger is the pointer, so nothing is marked as pointed at. With a mouse, the
     actions wait behind the date, and cover it. */
  @media (hover: hover) {
    .row:is(:focus-within, .focused) .face { background: var(--enamel-soft); box-shadow: inset 3px 0 0 var(--enamel); }
    .row:hover .face { background: var(--enamel-soft); }
    .face { grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: 'open thumb' 'meta thumb'; }
    .acts { grid-area: auto; position: absolute; right: 0.5rem; bottom: 0.35rem; margin: 0; padding-left: 0.3rem; background: var(--enamel-soft); border-radius: 0.45rem; opacity: 0; transition: opacity 0.12s; }
    .act { width: 2.25rem; height: 2.25rem; }
    .act:not(:first-child, :last-child) { display: grid; }
    .row:is(:hover, :focus-within, .focused) .acts { opacity: 1; }
  }

  @container side (min-width: 34rem) {
    .face { padding-block: 0.6rem; }
    .title { -webkit-line-clamp: 1; line-clamp: 1; font-size: 1.02rem; }
    .excerpt { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--steel); font-size: 0.92rem; margin-top: 0.1rem; }
    .thumb { width: 6rem; height: 4rem; }
    .act:not(:first-child, :last-child) { display: grid; }
  }
  @container side (min-width: 52rem) {
    @media (hover: hover) {
      .face { grid-template-columns: minmax(0, 1fr) 11rem 3.6rem; grid-template-areas: 'open meta when'; min-height: 4.6rem; padding-block: 0.45rem; }
      :global(.pictures) .face { grid-template-columns: minmax(0, 1fr) 11rem 3.6rem 6rem; grid-template-areas: 'open meta when thumb'; }
      .unseen .face::before { top: 1.36rem; }
      .unseen .face:not(:has(.excerpt))::before { top: calc(50% - 0.2rem); }
      .meta { display: contents; }
      .site { grid-area: meta; font-size: 0.85rem; }
      .when { grid-area: when; text-align: right; font-size: 0.85rem; }
      .state { display: none; }
      .thumb { height: 3.6rem; align-self: center; }
      .acts { grid-area: 1 / 2 / 2 / 4; justify-self: end; position: relative; right: -0.5rem; bottom: auto; }
      .row:is(:hover, :focus-within, .focused) .when { opacity: 0; }
      .row:is(:hover, :focus-within, .focused) .site { margin-right: 5.2rem; }
    }
  }
</style>
