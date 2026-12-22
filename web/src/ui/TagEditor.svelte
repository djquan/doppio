<script lang="ts">
  import { tooLong } from '../lib/limits.ts';

  interface Props {
    tags: string[];
    suggestions?: string[];
    label: string;
    /** Resolves to why the tags were not stored, or an empty string. */
    onchange: (tags: string[]) => Promise<string>;
  }
  let { tags, suggestions = [], label, onchange }: Props = $props();
  let draft = $state('');
  let failed = $state('');
  const id = `tags-${Math.random().toString(36).slice(2, 8)}`;

  const tagIn = (text: string) => text.trim().toLowerCase().replace(/\s+/g, '-');
  const problem = $derived(tooLong('tag', tagIn(draft)) || failed);

  async function store(next: string[]) {
    failed = await onchange(next);
    return !failed;
  }

  async function commit() {
    const typed = draft;
    const t = tagIn(typed);
    if (tooLong('tag', t)) return;
    if ((!t || tags.includes(t) || (await store([...tags, t]))) && draft === typed) draft = '';
  }
</script>

<div class="tags">
  <ul aria-label={label}>
    {#each tags as t (t)}
      <li>
        <span>{t}</span>
        <button type="button" aria-label="Remove tag {t}" onclick={() => store(tags.filter((x) => x !== t))}>
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d="m2 2 8 8M10 2 2 10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
        </button>
      </li>
    {/each}
  </ul>
  <input
    class="input"
    list={id}
    placeholder="Add a tag"
    aria-label="Add a tag"
    bind:value={draft}
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ',') {
        e.preventDefault();
        e.stopPropagation();
        void commit();
      } else if (e.key === 'Backspace' && !draft && tags.length) void store(tags.slice(0, -1));
    }}
    oninput={() => (failed = '')}
    onblur={commit}
    autocomplete="off"
    autocapitalize="off"
  />
  <datalist {id}>{#each suggestions.filter((s) => !tags.includes(s)) as s (s)}<option value={s}></option>{/each}</datalist>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
</div>

<style>
  .tags { display: grid; gap: 0.4rem; }
  ul { display: flex; flex-wrap: wrap; gap: 0.35rem; }
  li { display: inline-flex; align-items: center; gap: 0.1rem; background: var(--enamel-soft); border-radius: 1rem; padding: 0 0.15rem 0 0.7rem; font-size: 0.88rem; min-height: 1.9rem; }
  li button { display: grid; place-items: center; width: 1.75rem; height: 1.75rem; border-radius: 50%; color: var(--steel); }
  li button:hover { color: var(--ink); background: var(--rule); }
  .input { min-height: 2rem; padding: 0.2rem 0; border: 0; border-bottom: 1px solid var(--rule); border-radius: 0; background: transparent; font-size: 0.9rem; max-width: 14rem; }
  .input:focus { border-bottom-color: var(--ink); outline: none; }
  .input:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
</style>
