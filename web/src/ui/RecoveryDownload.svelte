<script lang="ts">
  import { onDestroy } from 'svelte';
  import { download } from '../lib/download.ts';
  import { recoveryParts } from '../lib/recoveryParts.ts';

  let { label, name, read, current, disabled = false }: {
    label: string;
    name: string;
    read: () => Promise<readonly object[]>;
    current: () => boolean | Promise<boolean>;
    disabled?: boolean;
  } = $props();

  let busy = $state(false);
  let failed = $state(false);
  let parts = $state.raw<Blob[]>([]);
  let closed = false;
  onDestroy(() => { closed = true; });

  async function save(part?: number) {
    if (busy || disabled) return;
    busy = true;
    failed = false;
    try {
      const files = part === undefined ? recoveryParts(await read()) : parts;
      if (!await current() || closed) return;
      if (part !== undefined) download(files[part]!, `${name}-part-${part + 1}-of-${files.length}.json`);
      else if (files.length === 1) download(files[0]!, `${name}.json`);
      else parts = files;
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }
</script>

{#if parts.length}
  <span class="parts">
    <span>Save every part. You can import each file separately.</span>
    {#each parts as part, index (part)}
      <button class="btn" type="button" disabled={disabled || busy} onclick={() => save(index)}>Download part {index + 1} of {parts.length}</button>
    {/each}
    <button class="btn quiet" type="button" disabled={busy} onclick={() => (parts = [])}>Close downloads</button>
  </span>
{:else}
  <button class="btn" type="button" disabled={disabled || busy} onclick={() => save()}>{busy ? 'Preparing download…' : label}</button>
{/if}
{#if failed}<span role="alert">Could not prepare the download. Try again.</span>{/if}

<style>
  .parts { display: flex; flex-wrap: wrap; gap: 0.5rem; align-items: center; }
  .parts > span { flex-basis: 100%; }
</style>
