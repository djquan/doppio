<script lang="ts">
  import type { Subscription } from '../api/types.ts';
  import { addressOf, foldersOf, isNewsletter, nameOf } from '../lib/feeds.ts';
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
  const newsletter = $derived(isNewsletter(feed));
  // Untouched fields follow sync while the other field is being edited.
  let title = $state<string>();
  let folder = $state<string>();
  let problem = $state('');
  let sure = $state(false);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const patch: { title?: string; folder?: string } = {};
    if (title?.trim() && title.trim() !== name) patch.title = title.trim();
    if (folder !== undefined && folder.trim() !== (feed.folder ?? '')) patch.folder = folder.trim();
    if (Object.keys(patch).length) problem = await change((m) => m.editSubscription(feed.id, patch));
    if (!problem) onclose();
  }

  async function unfollow() {
    if (!(await changeAndSay((m) => m.unfollow(feed.id), newsletter ? `Doppio no longer shows ${name}. You can bring it back under Settings, Newsletters.` : `Unfollowed ${name}.`))) return;
    onclose();
    onunfollowed?.();
  }
</script>

<Popup label="Edit {name}" {from} {onclose}>
  <form onsubmit={save}>
    <label class="field"><span>Name</span><input class="input" value={title ?? name} oninput={(e) => {
      const value = e.currentTarget.value;
      title = value === name ? undefined : value;
      problem = '';
    }} /></label>
    <label class="field"><span>Folder</span><input class="input" list="folders" value={folder ?? feed.folder ?? ''} placeholder="None" oninput={(e) => {
      const value = e.currentTarget.value;
      folder = value === (feed.folder ?? '') ? undefined : value;
      problem = '';
    }} /></label>
    <datalist id="folders">{#each foldersOf(subs) as f (f)}<option value={f}></option>{/each}</datalist>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <p class="hint">{addressOf(feed)}</p>
    <div class="row">
      <button type="submit" class="btn primary">Save</button>
      <button type="button" class="btn quiet" onclick={onclose}>Cancel</button>
    </div>
    <hr />
    {#if sure}
      <p class="hint">{newsletter ? 'Doppio leaves out the mails of this sender from now on. You still receive them in your mailbox. ' : 'New articles stop. '}What you moved, tagged or highlighted stays.</p>
      <div class="row">
        <button type="button" class="btn small primary" onclick={unfollow}>{newsletter ? 'Stop showing' : 'Unfollow'} {name}</button>
        <button type="button" class="btn small quiet" onclick={() => (sure = false)}>{newsletter ? 'Keep showing' : 'Keep following'}</button>
      </div>
    {:else}
      <button type="button" class="btn small quiet" onclick={() => (sure = true)}>{newsletter ? 'Stop showing' : 'Unfollow'}</button>
    {/if}
  </form>
</Popup>

<style>
  form { display: grid; gap: 0.8rem; padding: 0.6rem; justify-items: stretch; }
  .hint { overflow-wrap: anywhere; }
  .row { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  form > .btn { justify-self: start; }
</style>
