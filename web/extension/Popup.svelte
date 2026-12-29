<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { settle } from '../src/api/client.ts';
  import type { Document, Location, PatchDocumentRequest } from '../src/api/types.ts';
  import { tagPatch } from '../src/lib/tags.ts';
  import Brand from '../src/ui/Brand.svelte';
  import Choices from '../src/ui/Choices.svelte';
  import Icon from '../src/ui/Icon.svelte';
  import TagEditor from '../src/ui/TagEditor.svelte';
  import { apiOf, connection, hasNewer, libraryOf, type Connection } from './connection.ts';
  import { tell, type Answer, type Saved, type SaveRequest } from './messages.ts';
  import KindleNotice from './kindle/KindleNotice.svelte';

  const PLACES = [['inbox', 'Inbox'], ['later', 'Later'], ['archive', 'Archive']] as const satisfies readonly (readonly [Location, string])[];

  let to = $state.raw<Connection | null>(null);
  let page = $state.raw<Omit<SaveRequest, 'replace'> | null>(null);
  let saved = $state.raw<Saved | null>(null);
  let doc = $state.raw<Document | null>(null);
  let trouble = $state('');
  let removed = $state(false);
  let replaced = $state(false);
  let newer = $state(false);
  let heading = $state<HTMLElement>();

  async function send(replace: boolean): Promise<Saved> {
    if (!to) return { ok: false, why: 'not-connected', message: '' };
    // Chrome can end the worker that saves, and then the message fails.
    const answer = await tell<Saved>({ kind: 'save', library: libraryOf(to), ...page!, replace }).catch((): Saved => ({ ok: false, why: 'refused', message: 'The browser stopped the save before it was done.' }));
    void chrome.action.setBadgeText({ tabId: page!.tabId, text: '' }).catch(() => {});
    return answer;
  }
  async function save() {
    saved = doc = null;
    trouble = '';
    removed = replaced = false;
    saved = await send(false);
    if (saved.ok) doc = saved.document;
  }
  async function replace() {
    trouble = '';
    const answer = await send(true);
    if (answer.ok) {
      doc = answer.document;
      await say(() => (replaced = true));
    } else trouble = answer.message;
  }
  /** The button that was pressed goes away, so the focus goes to what is said instead. */
  async function say(change: () => void) {
    change();
    await tick();
    heading?.focus();
  }

  onMount(async () => {
    to = await connection();
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    page = { tabId: tab?.id ?? -1, url: tab?.url ?? '', title: tab?.title ?? '', loading: tab?.status === 'loading' };
    await save();
    newer = !!to && (await hasNewer(to));
  });

  const params = () => ({ path: { id: doc!.id } });
  let lastAt = 0;
  let waiting = 0;
  let reread = false;
  /**
   * Shown and sent at once, because the popup may close and the next change builds on this one.
   * Tag edits carry the list shown here so unrelated edits can arrive in any order.
   */
  async function patch(change: Omit<PatchDocumentRequest, 'at'>): Promise<string> {
    if (waiting++) reread = true;
    const target = params();
    const at = lastAt = Math.max(Date.now(), lastAt + 1);
    if (doc) doc = { ...doc, tags: change.tags ?? doc.tags, location: change.location ?? doc.location };
    const res = await settle<Document>(apiOf(to!, { keepalive: true }).PATCH('/api/v1/documents/{id}', { params: target, body: { ...change, at } }));
    if (!res.ok) reread = true;
    if (!--waiting && doc?.id === target.path.id) {
      if (reread) {
        reread = false;
        const sent = lastAt;
        const now = await settle<Document>(apiOf(to!).GET('/api/v1/documents/{id}', { params: target }));
        if (now.ok && lastAt === sent && doc?.id === target.path.id) doc = now.data;
      } else if (res.ok) doc = res.data;
    }
    return res.ok ? '' : res.failure.message;
  }
  const move = async (location: Location) => void (trouble = await patch({ location }));
  async function remove() {
    const answer = await tell<Answer<object>>({ kind: 'remove', library: libraryOf(to!), document: doc!.id });
    if (answer.ok) await say(() => (removed = true));
    else trouble = answer.message;
  }
</script>

<main>
  <header><Brand size={22} /><strong>Doppio</strong>{#if to}<button type="button" class="btn quiet small" onclick={() => chrome.runtime.openOptionsPage()}>Settings</button>{/if}</header>

  <div class="said" role="status">
    {#if !saved}
      <h1>Saving</h1>
      <p class="hint name">{page?.title ?? ''}</p>
    {:else if removed}
      <h1 tabindex="-1" bind:this={heading}>Removed</h1>
      <p class="hint">The page is not in your library any more.</p>
    {:else if saved.ok && doc}
      <h1 tabindex="-1" bind:this={heading}><Icon name="check" size={20} />{replaced ? 'Replaced' : saved.isNew ? 'Saved' : 'Already in Doppio'}</h1>
      <p class="name">{doc.title}</p>
      {#if !saved.whole && doc.content_state !== 'ready'}<p class="hint">Only the link was saved. Doppio fetches the page itself, so what is behind a login may be missing.</p>{/if}
      {#if saved.highlighting}<p class="hint">Select text on the page to highlight it.</p>{/if}
    {:else if !saved.ok}
      {#if saved.why === 'not-connected'}
        <h1>Connect to your Doppio</h1>
        <p class="hint">You do this once. After that, one press saves the page you are on.</p>
      {:else if saved.why === 'not-a-page'}
        <h1>Nothing to save here</h1>
        <p class="hint">Doppio saves pages from the web. This one belongs to the browser or to this computer.</p>
      {:else if saved.why === 'too-early'}
        <h1>Not saved yet</h1>
        <p class="hint">The page had only just started to load. Close this and press the button again.</p>
      {:else if saved.why === 'signed-out'}
        <h1>Not saved</h1>
        <p class="hint">Doppio does not accept the token any more. Connect again with a new one.</p>
      {:else if saved.why === 'read-only'}
        <h1>Not saved</h1>
        <p class="hint">The extension has a read-only token, so it cannot save anything. Connect again with a token that has full access.</p>
      {:else if saved.why === 'unreachable'}
        <h1>Not saved</h1>
        <p class="hint">{to?.server} does not answer. Check that this computer is on the same network as your Doppio, or on your VPN.</p>
      {:else}
        <h1>Not saved</h1>
        <p class="hint">{saved.message}</p>
      {/if}
    {/if}
  </div>

  {#if doc && saved?.ok && !removed}
    <Choices label="Where it goes" joined options={PLACES} value={doc.location} onpick={(l) => void move(l)} />
    <TagEditor tags={doc.tags} label="Tags" onchange={(tags) => patch(tagPatch({ before: doc!.tags, tags }))} />
    {#if trouble}<p class="problem" role="alert">{trouble}</p>{/if}
    <footer>
      <a class="btn primary" href="{to!.server}/#/read/{doc.id}" target="_blank" rel="noopener">Open in Doppio</a>
      {#if saved.isNew}<button type="button" class="btn quiet" onclick={remove}>Remove</button>
      {:else if saved.whole && !replaced}<button type="button" class="btn quiet" onclick={replace}>Replace copy</button>{/if}
    </footer>
  {:else if removed || (saved && !saved.ok && (saved.why === 'unreachable' || saved.why === 'refused'))}
    <footer><button type="button" class="btn primary" onclick={save}>{removed ? 'Save again' : 'Try again'}</button></footer>
  {:else if saved && !saved.ok && ['not-connected', 'signed-out', 'read-only'].includes(saved.why)}
    <footer><button type="button" class="btn primary" onclick={() => chrome.runtime.openOptionsPage()}>Connect</button></footer>
  {/if}
  {#if newer}<p class="hint">Your Doppio has a newer version of this extension. <a href="{to!.server}/#/settings/account" target="_blank" rel="noopener">Get it in the settings</a></p>{/if}
  {#if to}<KindleNotice {to} />{/if}
</main>

<style>
  main { width: 22rem; padding: 0.9rem 1rem 1rem; display: grid; gap: 0.9rem; }
  header { display: flex; align-items: center; gap: 0.5rem; }
  header .btn { margin-left: auto; margin-right: -0.6rem; color: var(--steel); }
  .said { display: grid; gap: 0.25rem; min-height: 3.4rem; align-content: start; }
  h1 { display: flex; align-items: center; gap: 0.4rem; font-size: 1.15rem; line-height: 1.3; }
  .name { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  h1:focus { outline: none; }
  footer { display: flex; gap: 0.4rem; }
  a.btn { text-decoration: none; }
</style>
