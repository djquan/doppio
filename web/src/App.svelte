<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { openSave, helpDialog } from './app/dialogs.ts';
  import { screenActions } from './app/keyctx.ts';
  import { createMatcher, type KeyActions, type Scope } from './app/keys.ts';
  import { go, route } from './app/router.ts';
  import { app, boot } from './app/session.svelte.ts';
  import { urlIn } from './lib/format.ts';
  import Auth from './ui/Auth.svelte';
  import KeyHelp from './ui/KeyHelp.svelte';
  import ListScreen from './ui/ListScreen.svelte';
  import Nav from './ui/Nav.svelte';
  import SaveDialog from './ui/SaveDialog.svelte';
  import ScreenMissing from './ui/ScreenMissing.svelte';
  import StorageTrouble from './ui/StorageTrouble.svelte';
  import Toasts from './ui/Toasts.svelte';
  import UpdatePrompt from './ui/UpdatePrompt.svelte';
  import { onMount } from 'svelte';

  const current = fromStore(route);
  const screens = fromStore(screenActions);

  const Reader = () => import('./ui/Reader.svelte');
  const FeedScreen = () => import('./ui/FeedScreen.svelte');
  const Highlights = () => import('./ui/HighlightsScreen.svelte');
  const Search = () => import('./ui/SearchScreen.svelte');
  const Settings = () => import('./ui/SettingsScreen.svelte');

  onMount(() => void boot());

  const matcher = createMatcher();

  function typing(t: EventTarget | null): boolean {
    const el = t as HTMLElement | null;
    return !!el && (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName));
  }

  function onKey(e: KeyboardEvent) {
    if (app.phase !== 'ready' || e.metaKey || e.ctrlKey || e.altKey || typing(e.target)) return;
    if (document.querySelector('dialog[open]')) return;
    const scopes: Scope[] = [current.current.name === 'read' ? 'reader' : 'list', 'everywhere'];
    const actions: KeyActions = {
      go: (href) => go(href),
      help: () => helpDialog.set(true),
      focusSearch: () => {
        if (current.current.name === 'search') document.querySelector<HTMLInputElement>('#search-q')?.focus();
        else go('#/search');
      },
      ...screens.current,
    };
    const hit = matcher.press(e.key, scopes);
    if (hit === 'wait') return;
    if (hit) {
      e.preventDefault();
      hit.run(actions);
    }
  }

  function onPaste(e: ClipboardEvent) {
    if (app.phase !== 'ready' || typing(e.target)) return;
    const url = urlIn(e.clipboardData?.getData('text') ?? '');
    if (url) {
      e.preventDefault();
      openSave(url);
    }
  }
</script>

<svelte:window onkeydown={onKey} onpaste={onPaste} />

{#if app.phase === 'boot'}
  <p class="boot" role="status">Opening Doppio.</p>
{:else if app.phase === 'unreachable'}
  <main class="boot">
    <h1>Cannot reach the server</h1>
    <p class="hint">{app.failure?.message}</p>
    <button class="btn primary" type="button" onclick={() => location.reload()}>Try again</button>
  </main>
{:else if app.phase === 'setup'}
  <Auth mode="setup" />
{:else if app.phase === 'login'}
  {#if current.current.name === 'join'}
    <Auth mode="join" code={current.current.code} />
  {:else}
    <Auth mode="login" />
  {/if}
{:else}
  <Nav />
  <main id="main" class={["main", current.current.name === 'read' && "reading"]} tabindex="-1">
    {#key `${app.user?.id} ${current.current.name === 'read' ? current.current.id : current.current.name}`}
      {#if current.current.name === 'list'}
        {#key current.current.place}<ListScreen place={current.current.place} />{/key}
      {:else if current.current.name === 'read'}
        {#await Reader() then m}<m.default id={current.current.id} highlight={current.current.highlight} />{:catch}<ScreenMissing />{/await}
      {:else if current.current.name === 'feed'}
        {#await FeedScreen() then m}<m.default sub={current.current.sub} />{:catch}<ScreenMissing />{/await}
      {:else if current.current.name === 'highlights'}
        {#await Highlights() then m}<m.default tag={current.current.tag} />{:catch}<ScreenMissing />{/await}
      {:else if current.current.name === 'search'}
        {#await Search() then m}<m.default q={current.current.q} />{:catch}<ScreenMissing />{/await}
      {:else if current.current.name === 'settings'}
        {#await Settings() then m}<m.default tab={current.current.tab} />{:catch}<ScreenMissing />{/await}
      {:else}
        <ListScreen place="inbox" />
      {/if}
    {/key}
  </main>
  <SaveDialog />
  <KeyHelp />
  {#if app.signedOut}<Auth mode="login" inline />{/if}
{/if}
{#if app.trouble}<StorageTrouble trouble={app.trouble} over={app.phase === 'ready'} />{/if}
<Toasts />
<UpdatePrompt />

<style>
  .boot { min-height: 100dvh; display: grid; place-content: center; justify-items: center; gap: 0.8rem; color: var(--steel); padding: 1rem; text-align: center; }
  .main { min-height: 100dvh; padding-bottom: calc(var(--nav-h) + var(--safe-b) + 1rem); outline: none; }
  .main.reading { padding-bottom: 0; }
  @media (min-width: 900px) {
    .main { margin-left: 14.5rem; padding-bottom: 3rem; }
    .main.reading { padding-bottom: 0; }
  }
</style>
