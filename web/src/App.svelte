<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { openFiles, openSave, helpDialog, saveDialog } from './app/dialogs.ts';
  import { screenActions } from './app/keyctx.ts';
  import { createMatcher, keyOf, ownsKey, type KeyActions, type Scope } from './app/keys.ts';
  import { go, route } from './app/router.ts';
  import { app, boot } from './app/session.svelte.ts';
  import { undoLast } from './app/undo.ts';
  import { urlIn } from './lib/format.ts';
  import Auth from './ui/Auth.svelte';
  import DeleteDialog from './ui/DeleteDialog.svelte';
  import KeyHelp from './ui/KeyHelp.svelte';
  import Panes from './ui/Panes.svelte';
  import SaveDialog from './ui/SaveDialog.svelte';
  import StorageTrouble from './ui/StorageTrouble.svelte';
  import Toasts from './ui/Toasts.svelte';
  import { storeDrafts } from './ui/noteDraft.ts';
  import UpdatePrompt from './ui/UpdatePrompt.svelte';
  import { onMount } from 'svelte';

  const current = fromStore(route);
  const screens = fromStore(screenActions);

  onMount(() => void boot());

  /** Before the first download, every highlight would look deleted. */
  const libraryOf = $derived(app.mutations && app.status.ready ? app.user?.id : undefined);
  $effect(() => {
    if (libraryOf) void storeDrafts(libraryOf);
  });

  const matcher = createMatcher();

  /** The page itself is in use, not a dialog on top of it. */
  const pageHasKeys = () => app.phase === 'ready' && !document.querySelector('dialog[open]');

  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || !pageHasKeys() || e.metaKey || e.ctrlKey || e.altKey || ownsKey(e.target, e.key)) return;
    const { reader, list, review } = screens.current;
    const scopes: Scope[] = [...(reader ? (['reader'] as const) : []), ...(list ? (['list'] as const) : []), ...(review ? (['review'] as const) : []), 'everywhere'];
    const actions: KeyActions = {
      go: (href) => go(href),
      help: () => helpDialog.set(true),
      undo: () => void undoLast(),
      focusSearch: () => {
        const box = document.querySelector<HTMLInputElement>('#search-q');
        if (box) box.focus();
        else go('#/search');
      },
      ...screens.current,
    };
    const hit = matcher.press(keyOf(e), scopes);
    if (hit === 'wait') return;
    if (hit) {
      e.preventDefault();
      if (!e.repeat || hit.held) hit.run(actions);
    }
  }

  function onPaste(e: ClipboardEvent) {
    if (!pageHasKeys() || ownsKey(e.target, 'v')) return;
    const url = urlIn(e.clipboardData?.getData('text') ?? '');
    if (url) {
      e.preventDefault();
      openSave(url);
    }
  }

  /** Files dropped anywhere are to be saved. Without this the browser would leave the app to show one. */
  const carriesFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
  function onDragOver(e: DragEvent) {
    if (!carriesFiles(e)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = app.phase === 'ready' ? 'copy' : 'none';
  }
  function onDrop(e: DragEvent) {
    if (!carriesFiles(e)) return;
    e.preventDefault();
    const files = [...e.dataTransfer!.files];
    if (files.length && (pageHasKeys() || saveDialog.get().open)) openFiles(files);
  }
</script>

<svelte:window onkeydown={onKey} onpaste={onPaste} ondragover={onDragOver} ondrop={onDrop} />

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
{:else if app.user}
  {#key app.user.id}<Panes />{/key}
  <SaveDialog />
  <KeyHelp />
  <DeleteDialog />
  {#if app.signedOut}<Auth mode="login" inline />{/if}
{/if}
{#if app.trouble}<StorageTrouble trouble={app.trouble} over={app.phase === 'ready'} />{/if}
<Toasts />
<UpdatePrompt />

<style>
  .boot { min-height: 100dvh; display: grid; place-content: center; justify-items: center; gap: 0.8rem; color: var(--steel); padding: 1rem; text-align: center; }
</style>
