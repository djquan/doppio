<script lang="ts">
  import type { Document, Location } from '../api/types.ts';
  import { age, host } from '../lib/format.ts';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    doc: Document;
    /** The place this list shows. A document that is no longer there is shown as moved. */
    place: Location;
    focused?: boolean;
    onmove: (id: string, to: Location) => void;
    onundo: (id: string) => void;
    onfocus?: (id: string) => void;
  }
  let { doc, place, focused = false, onmove, onundo, onfocus }: Props = $props();

  const moved = $derived(doc.location !== place);
  const labels: Record<Location, string> = { inbox: 'Moved to inbox', later: 'Saved for later', archive: 'Archived', feed: 'Moved to feed' };
  const targets: Record<Location, { to: Location; icon: IconName; label: string }[]> = {
    inbox: [{ to: 'later', icon: 'later', label: 'Read later' }, { to: 'archive', icon: 'archive', label: 'Archive' }],
    feed: [{ to: 'later', icon: 'later', label: 'Read later' }, { to: 'archive', icon: 'archive', label: 'Archive' }],
    later: [{ to: 'inbox', icon: 'inbox', label: 'Move to inbox' }, { to: 'archive', icon: 'archive', label: 'Archive' }],
    archive: [{ to: 'inbox', icon: 'inbox', label: 'Move to inbox' }, { to: 'later', icon: 'later', label: 'Read later' }],
  };
  const site = $derived(doc.site_name || host(doc.url));
  const partial = $derived(doc.progress > 0.02 && doc.progress < 0.97);
</script>

{#if moved}
  <li class="row gone" data-id={doc.id}>
    <span class="msg" role="status">{labels[doc.location]}: <span class="t">{doc.title}</span></span>
    <button type="button" class="btn quiet small" onclick={() => onundo(doc.id)}>Undo</button>
  </li>
{:else}
  <li class={["row", !doc.seen && "unseen", focused && "focused"]} data-id={doc.id}>
    <a class="open" href={`#/read/${doc.id}`} onfocus={() => onfocus?.(doc.id)}>
      {#if !doc.seen}<span class="sr">Unread. </span>{/if}<span class="title">{doc.title}</span>
      {#if doc.excerpt}<span class="excerpt">{doc.excerpt}</span>{/if}
    </a>
    <span class="meta">
      <span class="site">{site}</span>
      {#if doc.content_state === 'pending'}<span class="state">Fetching</span>{/if}
      <span class="when num">{age(doc.sort_at)}</span>
    </span>
    <span class="acts">
      {#each targets[place] as t (t.to)}
        <button type="button" class="act" aria-label={t.label} title={t.label} onclick={() => onmove(doc.id, t.to)}><Icon name={t.icon} size={20} /></button>
      {/each}
    </span>
    {#if partial}<span class="progress" aria-hidden="true"><i style:width="{Math.round(doc.progress * 100)}%"></i></span>{/if}
  </li>
{/if}

<style>
  .row { position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: 'open acts' 'meta acts'; align-items: center; column-gap: 0.5rem; padding: 0.55rem 0.5rem 0.55rem 1.1rem; border-bottom: 1px solid var(--rule); }
  .row.unseen::before { content: ''; position: absolute; left: 0.4rem; top: 1.05rem; width: 0.4rem; height: 0.4rem; background: var(--enamel); border-radius: 1px; }
  .row.focused { background: var(--enamel-soft); box-shadow: inset 3px 0 0 var(--enamel); }
  .open { grid-area: open; text-decoration: none; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; font-weight: 450; line-height: 1.3; }
  .open::after { content: ''; position: absolute; inset: 0; }
  .unseen .title { font-weight: 650; }
  .excerpt { display: none; }
  .meta { grid-area: meta; display: flex; gap: 0.9rem; font-size: 0.82rem; color: var(--steel); min-width: 0; }
  .site { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .when { flex: none; }
  .acts { grid-area: acts; display: flex; position: relative; z-index: 1; }
  .act { display: grid; place-items: center; width: 2.75rem; height: 2.75rem; color: var(--steel); border-radius: 0.45rem; }
  .act:hover { background: var(--rule); color: var(--ink); }
  .progress { position: absolute; left: 0; right: 0; bottom: -1px; height: 2px; }
  .progress i { display: block; height: 100%; background: var(--enamel); opacity: 0.6; }
  .row.gone { grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: 'msg undo'; color: var(--steel); padding-block: 0.3rem; }
  .gone .msg { grid-area: msg; font-size: 0.92rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .gone .t { color: var(--ink); }

  @media (min-width: 900px) {
    .row { grid-template-columns: minmax(0, 1fr) 12rem 3.5rem 5.5rem; grid-template-areas: 'open meta when acts'; padding: 0.15rem 1.1rem; min-height: 2.75rem; }
    /* The ellipsis is drawn in the style of the line, so the line is styled as the excerpt. */
    .open { display: block; white-space: nowrap; text-overflow: ellipsis; overflow: hidden; color: var(--steel); font-weight: 400; }
    .title { color: var(--ink); font-weight: 450; }
    .excerpt { display: inline; margin-left: 0.8rem; }
    .meta { display: contents; }
    .site { grid-area: meta; }
    .when { grid-area: when; text-align: right; }
    .state { display: none; }
    .acts { justify-content: end; margin-right: -0.75rem; }
    .row.unseen::before { top: 50%; margin-top: -0.2rem; }
  }
  /* With a mouse, the actions wait behind the date and take its place. */
  @media (min-width: 900px) and (hover: hover) {
    .row { grid-template-columns: minmax(0, 1fr) 12rem 5.5rem; grid-template-areas: 'open meta end'; }
    .when, .acts { grid-area: end; transition: opacity 0.12s; }
    .acts { opacity: 0; }
    .row:is(:hover, :focus-within, .focused) .acts { opacity: 1; }
    .row:is(:hover, :focus-within, .focused) .when { opacity: 0; }
  }
</style>
