<script lang="ts">
  import type { SettingsTab } from '../app/router.ts';
  import AccountSettings from './AccountSettings.svelte';
  import FeedsSettings from './FeedsSettings.svelte';
  import NewslettersSettings from './NewslettersSettings.svelte';
  import ReadingSettings from './ReadingSettings.svelte';
  import ScreenHead from './ScreenHead.svelte';

  let { tab }: { tab: SettingsTab } = $props();
  const tabs: { id: SettingsTab; label: string }[] = [
    { id: 'feeds', label: 'Feeds' },
    { id: 'newsletters', label: 'Newsletters' },
    { id: 'account', label: 'Account' },
    { id: 'reading', label: 'Reading' },
  ];
</script>

<ScreenHead title="Settings" showSave={false} />
<nav class="tabs" aria-label="Settings sections">
  {#each tabs as t (t.id)}
    <a href={`#/settings/${t.id}`} aria-current={tab === t.id ? 'page' : undefined}>{t.label}</a>
  {/each}
</nav>

<div class="pane">
  {#if tab === 'feeds'}
    <FeedsSettings />
  {:else if tab === 'newsletters'}
    <NewslettersSettings />
  {:else if tab === 'account'}
    <AccountSettings />
  {:else}
    <ReadingSettings />
  {/if}
</div>

<style>
  .tabs { --pad: clamp(0.3rem, 2vw, 0.9rem); display: flex; padding: 0 calc(1.1rem - var(--pad)); overflow-x: auto; scrollbar-width: none; box-shadow: inset 0 -1px var(--rule); }
  .tabs a { flex: none; text-decoration: none; padding: 0 var(--pad); white-space: nowrap; min-height: 2.75rem; display: inline-flex; align-items: center; color: var(--steel); font-weight: 560; border-bottom: 3px solid transparent; }
  .tabs a[aria-current='page'] { color: var(--ink); border-bottom-color: var(--enamel); }
  @container side (max-width: 21.5rem) {
    .tabs { display: grid; grid-template-columns: 0.85fr 1.15fr; padding: 0; }
    .tabs a { justify-content: center; padding: 0; font-size: 0.94rem; }
  }
  .pane { padding: 1.4rem 1.1rem 2rem; columns: 2 30rem; column-gap: 4rem; max-width: 96rem; }
  .pane :global(h2) { font-size: 1.15rem; letter-spacing: -0.005em; }
  .pane :global(section) { display: grid; gap: 0.9rem; break-inside: avoid; margin-bottom: 2rem; max-width: 44rem; }
  .pane :global(.row) { display: flex; gap: 0.5rem; align-items: end; flex-wrap: wrap; }
  .pane :global(.row .field) { flex: 1 1 14rem; }
</style>
