<script lang="ts">
  import type { Attachment } from 'svelte/attachments';
  import { tooLong } from '../lib/limits.ts';
  import Icon from './Icon.svelte';

  interface Props {
    tags: string[];
    suggestions?: string[];
    label: string;
    /** Resolves to why the tags were not stored, or an empty string. */
    onchange: (tags: string[]) => Promise<string>;
    /** Show a button first, and the field once it is asked for. */
    quiet?: boolean;
    /** Was the field asked for? */
    asked?: boolean;
  }
  let { tags, suggestions = [], label, onchange, quiet = false, asked = $bindable(false) }: Props = $props();
  const field = $derived(!quiet || asked);
  const focus: Attachment<HTMLElement> = (el) => void (quiet && asked && el.focus());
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

<div class={['tags', quiet && 'quiet']}>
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
  {#if field}<input
    class="input"
    {@attach focus}
    list={id}
    placeholder="Add a tag"
    aria-label="Add a tag"
    bind:value={draft}
    onfocus={() => (asked = true)}
    onkeydown={(e) => {
      if (e.key === 'Enter' || e.key === ',') {
        e.preventDefault();
        e.stopPropagation();
        void commit();
      } else if (e.key === 'Backspace' && !draft && tags.length) void store(tags.slice(0, -1));
    }}
    oninput={() => (failed = '')}
    onblur={async () => {
      await commit();
      if (!draft) asked = false;
    }}
    autocomplete="off"
    autocapitalize="off"
  />{:else}<button type="button" class="add" aria-label="Add a tag" onclick={() => (asked = true)}><Icon name="tag" size={16} />{tags.length ? 'Tag' : 'Add a tag'}</button>{/if}
  <datalist {id}>{#each suggestions.filter((s) => !tags.includes(s)) as s (s)}<option value={s}></option>{/each}</datalist>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
</div>

<style>
  .tags { display: grid; gap: 0.4rem; }
  .quiet { display: flex; flex-wrap: wrap; align-items: center; }
  .quiet ul:empty { display: none; }
  .quiet .problem { flex-basis: 100%; }
  .add { margin-left: -0.5rem; display: inline-flex; align-items: center; gap: 0.35rem; min-height: 1.9rem; padding: 0 0.7rem 0 0.5rem; border-radius: 1rem; font-size: 0.88rem; color: var(--steel); }
  @media (pointer: coarse) {
    .add, li button { position: relative; }
    .add::after, li button::after { content: ''; position: absolute; inset: -0.45rem 0; }
  }
  .add:hover { background: var(--enamel-soft); color: var(--ink); }
  ul { display: flex; flex-wrap: wrap; gap: 0.35rem; }
  li { display: inline-flex; align-items: center; gap: 0.1rem; background: var(--enamel-soft); border-radius: 1rem; padding: 0 0.15rem 0 0.7rem; font-size: 0.88rem; min-height: 1.9rem; }
  li button { display: grid; place-items: center; width: 1.75rem; height: 1.75rem; border-radius: 50%; color: var(--steel); }
  li button:hover { color: var(--ink); background: var(--rule); }
  .input { min-height: 2rem; padding: 0.2rem 0; border: 0; border-bottom: 1px solid var(--rule); border-radius: 0; background: transparent; font-size: 0.9rem; max-width: 14rem; }
  .input:focus { border-bottom-color: var(--ink); outline: none; }
  .input:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
</style>
