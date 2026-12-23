<script lang="ts">
  import type { Subscription } from '../api/types.ts';
  import { foldersOf, nameOf } from '../lib/feeds.ts';
  import { change, changeAndSay } from './change.ts';
  import Popup from './Popup.svelte';

  interface Props {
    feed: Subscription;
    subs: Subscription[];
    from?: DOMRect | null;
    onclose: () => void;
    onunfollowed?: () => void;
  }
  let { feed, subs, from, onclose, onunfollowed }: Props = $props();

  const name = $derived(nameOf(feed));
  // svelte-ignore state_referenced_locally
  let title = $state(name);
  // svelte-ignore state_referenced_locally
  let folder = $state(feed.folder ?? '');
  let problem = $state('');
  let sure = $state(false);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const patch: { title?: string; folder?: string } = {};
    if (title.trim() && title.trim() !== name) patch.title = title.trim();
    if (folder.trim() !== (feed.folder ?? '')) patch.folder = folder.trim();
    if (Object.keys(patch).length) problem = await change((m) => m.editSubscription(feed.id, patch));
    if (!problem) onclose();
  }

  async function unfollow() {
    if (!(await changeAndSay((m) => m.unfollow(feed.id), `Unfollowed ${name}.`))) return;
    onclose();
    onunfollowed?.();
  }
</script>

<Popup label="Edit {name}" {from} {onclose}>
  <form onsubmit={save}>
    <label class="field"><span>Name</span><input class="input" bind:value={title} oninput={() => (problem = '')} /></label>
    <label class="field"><span>Folder</span><input class="input" list="folders" bind:value={folder} placeholder="None" oninput={() => (problem = '')} /></label>
    <datalist id="folders">{#each foldersOf(subs) as f (f)}<option value={f}></option>{/each}</datalist>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <p class="hint">{feed.feed_url}</p>
    <div class="row">
      <button type="submit" class="btn small primary">Save</button>
      <button type="button" class="btn small quiet" onclick={onclose}>Cancel</button>
    </div>
    <hr />
    {#if sure}
      <p class="hint">New articles stop. What you moved, tagged or highlighted stays.</p>
      <div class="row">
        <button type="button" class="btn small primary" onclick={unfollow}>Unfollow {name}</button>
        <button type="button" class="btn small quiet" onclick={() => (sure = false)}>Keep following</button>
      </div>
    {:else}
      <button type="button" class="btn small quiet" onclick={() => (sure = true)}>Unfollow</button>
    {/if}
  </form>
</Popup>

<style>
  form { display: grid; gap: 0.8rem; padding: 0.6rem; justify-items: stretch; }
  .hint { overflow-wrap: anywhere; }
  .row { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  form > .btn { justify-self: start; }
</style>
