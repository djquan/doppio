<script lang="ts">
  import { app } from '../app/session.svelte.ts';
  import { dates, describeFilter, durations, emptyFilter, types, type ArticleFilter } from '../lib/filters.ts';
  import { changeFilter, savedFilters } from '../replica/filters.ts';
  import Icon from './Icon.svelte';
  import Popup from './Popup.svelte';
  import type { Queue } from './queue.svelte.ts';

  let { queue }: { queue: Queue } = $props();
  let saved = $state.raw<Awaited<ReturnType<typeof savedFilters>>>([]);
  let draft = $state<ArticleFilter>({ ...emptyFilter });
  let name = $state('');
  let problem = $state('');
  let open = $state(false);
  let busy = $state(false);

  async function start() {
    const replica = app.replica;
    if (!replica) return;
    draft = { ...(queue.filter ?? emptyFilter) };
    name = problem = '';
    open = true;
    try {
      const result = await savedFilters(replica.db);
      if (replica === app.replica) saved = result;
    } catch {
      problem = 'Could not read saved filters on this device.';
    }
  }

  function apply(filter: ArticleFilter) {
    queue.filterBy(describeFilter(filter) ? filter : null);
    open = false;
  }

  async function store(label: string, filter: ArticleFilter | null) {
    const replica = app.replica;
    if (busy || !replica || replica.userId !== queue.user) return;
    busy = true;
    problem = '';
    try {
      const next = await changeFilter(replica.db, label, filter);
      if (replica !== app.replica) return;
      if (!next) {
        problem = 'A filter already has that name. Choose a different name.';
        return;
      }
      saved = next;
      if (filter && open) apply(filter);
    } catch {
      problem = 'Could not save filters on this device. Check available space and try again.';
    } finally {
      busy = false;
    }
  }
  function submit(event: SubmitEvent) {
    event.preventDefault();
    const filter = { ...draft, words: draft.words.trim(), publication: draft.publication.trim() };
    if (!name.trim()) return apply(filter);
    if (!describeFilter(filter)) {
      problem = 'Choose a filter or enter words to save.';
      return;
    }
    void store(name.trim(), filter);
  }
</script>

<button type="button" class="btn quiet small" aria-label="Filter articles" aria-pressed={!!queue.filter} title="Filter articles" aria-haspopup="dialog" disabled={busy} onclick={start}>
  <Icon name="filter" size={20} /><span class="word">Filter</span>
</button>
{#if open}
  <Popup label="Filter articles" width={440} onclose={() => (open = false)}>
    <form onsubmit={submit}>
      <div class="line">
        <h2>Filter articles</h2>
        <button type="button" class="btn quiet small" aria-label="Close filters" onclick={() => (open = false)}><Icon name="close" size={18} /></button>
      </div>
      {#if saved.length}
        <ul aria-label="Saved filters">
          {#each saved as item (item.name)}
            <li class="line">
              <button type="button" class="btn quiet small saved" disabled={busy} onclick={() => apply(item.filter)}>{item.name}</button>
              <button type="button" class="btn quiet small" disabled={busy} aria-label="Remove {item.name}" onclick={() => store(item.name, null)}><Icon name="close" size={16} /></button>
            </li>
          {/each}
        </ul>
      {/if}
      <label class="field">Words<input class="input" placeholder="Title, author, excerpt or tags" maxlength="200" bind:value={draft.words} /></label>
      <label class="field">Publication<input class="input" placeholder="Site name or host" maxlength="200" bind:value={draft.publication} /></label>
      <div class="pair">
        <label class="field">Type<select class="input" bind:value={draft.kind}>
          {#each Object.entries(types) as [key, label]}<option value={key}>{label}</option>{/each}
        </select></label>
        <label class="field">Reading time<select class="input" bind:value={draft.duration}>
          {#each Object.entries(durations) as [key, label]}<option value={key}>{label}</option>{/each}
        </select></label>
      </div>
      <label class="field">Date<select class="input" bind:value={draft.date}>
        {#each Object.entries(dates) as [key, label]}<option value={key}>{label}</option>{/each}
      </select></label>
      <label class="progress"><input type="checkbox" bind:checked={draft.unfinished} />In progress only</label>
      <label class="progress"><input type="checkbox" bind:checked={draft.downloaded} />Downloaded text only</label>
      <label class="field">Save as<input class="input" placeholder="Optional name for this device" maxlength="60" bind:value={name} /></label>
      {#if problem}<p class="hint" role="alert">{problem}</p>{/if}
      <div class="line">
        <button type="button" class="btn quiet" disabled={busy} onclick={() => { draft = { ...emptyFilter }; name = problem = ''; }}>Reset</button>
        <button type="submit" class="btn primary" disabled={busy}>{name.trim() ? 'Save and apply' : 'Apply filters'}</button>
      </div>
    </form>
  </Popup>
{/if}

<style>
  button[aria-pressed=true] { background: var(--enamel-soft); color: var(--enamel); }
  form { display: grid; gap: 0.7rem; padding: 0.55rem; grid-template-columns: minmax(0, 1fr); }
  .line, .progress { display: flex; align-items: center; gap: 0.5rem; }
  .line { justify-content: space-between; flex-wrap: wrap; }
  .pair { display: grid; gap: 0.6rem; grid-template-columns: repeat(auto-fit, minmax(min(100%, 9.5rem), 1fr)); }
  h2 { font-size: 1.1rem; }
  .progress { min-height: 2.75rem; }
  .progress input { width: 1.1rem; height: 1.1rem; accent-color: var(--enamel); }
  ul { padding: 0; border-block: 1px solid var(--rule); max-height: 25dvh; overflow: auto; }
  .saved { justify-content: start; text-align: left; overflow-wrap: anywhere; flex: 1; }
</style>
