<script lang="ts">
  import type { Subscription } from '../api/types.ts';
  import { hrefFor, type Route } from '../app/router.ts';
  import { byFolder, isNewsletter, nameOf } from '../lib/feeds.ts';
  import { closedFolders, toggleFolder } from '../app/folders.ts';
  import { app } from '../app/session.svelte.ts';
  import { fromStore } from 'svelte/store';
  import Icon from './Icon.svelte';

  interface Props {
    subs: Subscription[];
    unseen: Record<string, number>;
    current: Route;
    onpick?: () => void;
  }
  let { subs, unseen, current, onpick }: Props = $props();

  const closed = fromStore(closedFolders);
  const at = $derived(current.name === 'feed' ? current : null);
</script>

{#snippet feed(s: Subscription)}
  <li>
    <a href={hrefFor({ name: 'feed', sub: s.id })} title={s.title} aria-current={at?.sub === s.id ? 'page' : undefined} onclick={onpick}>
      {#if isNewsletter(s)}<span class="mail"><Icon name="mail" size={16} /><span class="sr">Newsletter</span></span>{/if}
      <span class="name">{nameOf(s)}</span>
      {#if s.problem}<span class="bad" title={s.problem}>Problem</span>{/if}
      {#if unseen[s.id]}<span class="n num" aria-label="{unseen[s.id]} unseen">{unseen[s.id]}</span>{/if}
    </a>
  </li>
{/snippet}

{#snippet folder(name: string, feeds: Subscription[], open: boolean, waiting: number)}
  <li>
    <div class="folder">
      <button type="button" aria-expanded={open} aria-label="Feeds in {name}" onclick={() => toggleFolder(app.user!.id, name)}><Icon name={open ? 'down' : 'next'} size={16} /></button>
      <a href={hrefFor({ name: 'feed', folder: name })} aria-current={at && !at.sub && at.folder === name ? 'page' : undefined} onclick={onpick}>
        <span class="name">{name}</span>
        {#if waiting}<span class="n num" aria-label="{waiting} unseen">{waiting}</span>{/if}
      </a>
    </div>
    {#if open}<ul class="inner">{#each feeds as s (s.id)}{@render feed(s)}{/each}</ul>{/if}
  </li>
{/snippet}

<ul class="tree" aria-label="Feeds">
  {#each byFolder(subs) as f (f.name)}
    {#if f.name === null}
      {#each f.feeds as s (s.id)}{@render feed(s)}{/each}
    {:else}
      {@render folder(f.name, f.feeds, !closed.current.includes(f.name), f.feeds.reduce((n, s) => n + (unseen[s.id] ?? 0), 0))}
    {/if}
  {/each}
</ul>

<style>
  a { flex: 1; min-width: 0; display: flex; align-items: center; gap: 0.5rem; min-height: var(--line, 2.1rem); padding: 0 var(--pad, 0.6rem); border-radius: 0.4rem; text-decoration: none; font-size: 0.9rem; }
  a:hover { background: var(--enamel-soft); }
  a[aria-current='page'] { background: var(--enamel-soft); font-weight: 650; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mail { flex: none; display: grid; color: var(--steel); }
  .n { margin-left: auto; flex: none; font-size: 0.82rem; color: var(--steel); }
  .bad { flex: none; font-size: 0.75rem; color: var(--steel); border: 1px solid var(--rule); border-radius: 0.3rem; padding: 0 0.3rem; }
  .folder { display: flex; align-items: center; }
  .folder button { flex: none; display: grid; place-items: center; width: var(--fold, 1.6rem); height: var(--line, 2.1rem); color: var(--steel); border-radius: 0.4rem; }
  .folder button:hover { background: var(--enamel-soft); }
  .folder a { font-weight: 560; padding-left: 0.2rem; }
  .inner { padding-left: calc(var(--fold, 1.6rem) + 0.2rem - var(--pad, 0.6rem)); }
</style>
