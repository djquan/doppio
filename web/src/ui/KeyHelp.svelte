<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { helpDialog } from '../app/dialogs.ts';
  import { BINDINGS, SCOPE_TITLES, keyLabel, type Scope } from '../app/keys.ts';

  const open = fromStore(helpDialog);
  let dialog = $state<HTMLDialogElement>();
  const scopes: Scope[] = ['list', 'reader', 'review', 'everywhere'];

  $effect(() => {
    if (open.current && !dialog?.open) dialog?.showModal();
    if (!open.current && dialog?.open) dialog.close();
  });
</script>

<dialog bind:this={dialog} onclose={() => helpDialog.set(false)} aria-labelledby="keys-title">
  <header>
    <h2 id="keys-title">Keyboard shortcuts</h2>
    <button type="button" class="btn quiet small" onclick={() => helpDialog.set(false)}>Close</button>
  </header>
  {#each scopes as scope (scope)}
    <section>
      <h3>{SCOPE_TITLES[scope]}</h3>
      <dl>
        {#each BINDINGS.filter((b) => b.scope === scope) as b (b.keys)}
          <dt>{#each keyLabel(b.keys) as k, i (i)}{#if i > 0} then {/if}<kbd>{k}</kbd>{/each}{#if b.also} or <kbd>{keyLabel(b.also)}</kbd>{/if}</dt>
          <dd>{b.label}</dd>
        {/each}
      </dl>
    </section>
  {/each}
</dialog>

<style>
  dialog { container-type: inline-size; border: 1px solid var(--rule); border-radius: 0.8rem; background: var(--surface); color: var(--ink); width: min(34rem, calc(100vw - 1.5rem)); max-height: 85dvh; padding: 1.1rem 1.3rem 1.3rem; }
  dialog::backdrop { background: var(--scrim); }
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.6rem; }
  h2 { font-size: 1.25rem; }
  h3 { font-size: 0.95rem; color: var(--steel); margin: 1rem 0 0.3rem; font-weight: 600; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 0.3rem 1rem; margin: 0; }
  dt { white-space: nowrap; }
  dd { margin: 0; }
  kbd { font-family: ui-monospace, Menlo, monospace; font-size: 0.85rem; border: 1px solid var(--rule); border-bottom-width: 2px; border-radius: 0.3rem; padding: 0.05rem 0.4rem; background: var(--raise); margin: 0 0.15rem; }
  @container (max-width: 19rem) {
    header { flex-wrap: wrap; gap: 0.5rem; }
    dl { grid-template-columns: minmax(0, 1fr); }
    dt { white-space: normal; }
    dd { margin-bottom: 0.6rem; }
  }
</style>
