<script lang="ts">
  import { tick } from 'svelte';
  import { settle } from '../api/client.ts';
  import type { FeedRule, FeedRules, Subscription } from '../api/types.ts';
  import { app } from '../app/state.svelte.ts';
  import { nameOf } from '../lib/feeds.ts';
  import { same } from '../lib/same.ts';

  let { subs }: { subs: Subscription[] } = $props();
  const names = $derived(new Map(subs.map((sub) => [sub.id, nameOf(sub)])));
  const destinations = { inbox: 'Inbox', later: 'Later', archive: 'Archive' } as const;
  let saved = $state.raw<FeedRules>();
  let busy = $state(false);
  let problem = $state('');
  let conflict = $state(false);
  let message = $state('');
  let removing = $state<number>();
  let editing = $state<number>();
  let draft = $state<FeedRule>();
  let trigger = $state<HTMLButtonElement>();
  let first = $state<HTMLSelectElement>();
  const max = 32;
  const locked = $derived(busy || conflict || !!draft || removing !== undefined);
  const missing = $derived(draft?.subscription_id && !names.has(draft.subscription_id));
  const ready = $derived(draft && !missing &&
    (draft.subscription_id || draft.phrase?.trim() || draft.author?.trim()) &&
    (draft.mark_seen || draft.location || draft.tag?.trim()) &&
    (editing !== undefined || (saved && saved.rules.length < max)));

  function conditions(rule: FeedRule): string {
    return [
      rule.subscription_id && (names.get(rule.subscription_id) ?? 'Unavailable feed'),
      rule.phrase && `“${rule.phrase}” in title or excerpt`,
      rule.author && `Author contains “${rule.author}”`,
    ].filter(Boolean).join(' · ');
  }

  function actions(rule: FeedRule): string {
    return [
      rule.location && rule.location !== 'feed' && `Move to ${destinations[rule.location]}`,
      rule.mark_seen && 'Mark as seen',
      rule.tag && `Tag “${rule.tag}”`,
    ].filter(Boolean).join(' · ');
  }

  async function load() {
    const engine = app.engine;
    if (!engine || busy) return;
    busy = true;
    problem = message = '';
    const result = await settle<FeedRules>(engine.api.GET('/api/v1/feed-rules'), { rules: 'list' });
    if (engine !== app.engine) return;
    busy = false;
    if (!result.ok) {
      problem = result.failure.status === 'network' ? 'Reconnect to load your rules.' : result.failure.message;
      return;
    }
    // The order can change on another device. Never edit a different rule by its old index.
    if (editing !== undefined && saved) {
      const old = saved.rules[editing];
      const match = result.data.rules.findIndex((rule) => same(rule, old));
      if (match === -1) {
        editing = undefined;
        message = 'The original rule changed or was removed. You can save your edit as a new rule.';
      } else editing = match;
    }
    saved = result.data;
    removing = undefined;
    conflict = false;
  }

  async function edit(button: HTMLButtonElement, index?: number) {
    trigger = button;
    editing = index;
    const rule = index !== undefined && saved?.rules[index];
    draft = rule ? { ...rule } : { mark_seen: false, location: null, subscription_id: null };
    problem = message = '';
    await tick();
    first?.focus();
  }

  async function cancel() {
    draft = undefined;
    editing = removing = undefined;
    if (!conflict) problem = '';
    await tick();
    trigger?.focus();
  }

  async function save(rules: FeedRule[], success: string) {
    const engine = app.engine;
    if (!saved || !engine || busy || conflict) return;
    busy = true;
    problem = message = '';
    const body = { version: saved.version, rules };
    const result = await settle<FeedRules>(engine.api.PUT('/api/v1/feed-rules', { body }), { rules: 'list' });
    if (engine !== app.engine) return;
    busy = false;
    if (!result.ok) {
      conflict = result.failure.status === 409;
      problem = result.failure.status === 'network' ? 'Reconnect to save your rules. Your changes are still here.' :
        result.failure.status === 404 ? 'That feed is no longer available. Choose another feed.' : result.failure.message;
      return;
    }
    saved = result.data;
    message = success;
    if (draft) await cancel();
    removing = undefined;
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!saved || !ready || !draft) return;
    const rule: FeedRule = {
      subscription_id: draft.subscription_id || null,
      phrase: draft.phrase?.trim() || null,
      author: draft.author?.trim() || null,
      mark_seen: draft.mark_seen,
      location: draft.location || null,
      tag: draft.tag?.trim() || null,
    };
    if (saved.rules.some((other, i) => i !== editing && same(rule, other))) {
      problem = 'This rule already exists.';
      return;
    }
    const rules = [...saved.rules];
    rules[editing ?? rules.length] = rule;
    void save(rules, 'Rule saved.');
  }

  function moveUp(index: number) {
    if (!saved || index < 1) return;
    const moving = saved.rules[index];
    if (!moving) return;
    const rules = saved.rules.filter((_, i) => i !== index);
    rules.splice(index - 1, 0, moving);
    void save(rules, 'Rule moved up.');
  }
</script>

<section aria-labelledby="rule-heading">
  <h2 id="rule-heading">Feed rules</h2>
  <p class="hint">Send favorite feeds to Inbox, tag new articles or mark them as seen. Rules also apply to new newsletters. Existing articles stay as they are.</p>
  {#if !saved}
    <div><button class="btn" disabled={busy} onclick={load}>{busy ? 'Loading rules…' : 'Manage rules'}</button></div>
  {:else}
    {#if saved.rules.length}
      <p class="hint">All matching rules apply. If two specify a destination, the first wins.</p>
      <ol aria-label="Feed rules">
        {#each saved.rules as rule, i}
          <li>
            <strong>{conditions(rule)}</strong>
            <div class="hint">{actions(rule)}</div>
            {#if removing === i}
              <p>Remove this rule for future articles?</p>
              <div class="row">
                <button class="btn small" disabled={busy} onclick={cancel}>Cancel</button>
                <button class="btn small danger" disabled={busy || conflict} onclick={() => saved && save(saved.rules.filter((_, n) => n !== i), 'Rule removed.')}>Confirm removal</button>
              </div>
            {:else}
              <div class="row">
                <button class="btn small" disabled={locked} aria-label="Edit rule {i + 1}" onclick={(e) => edit(e.currentTarget, i)}>Edit</button>
                {#if i > 0}<button class="btn small quiet" disabled={locked} aria-label="Move rule {i + 1} up" onclick={() => moveUp(i)}>Move up</button>{/if}
                <button class="btn small quiet" disabled={locked} aria-label="Remove rule {i + 1}" onclick={(e) => { trigger = e.currentTarget; removing = i; message = problem = ''; }}>Remove</button>
              </div>
            {/if}
          </li>
        {/each}
      </ol>
    {/if}
    <div>
      <button class="btn" disabled={busy || conflict || !!draft || removing !== undefined || saved.rules.length >= max} onclick={(e) => edit(e.currentTarget)}>Add rule</button>
      {#if saved.rules.length >= max}<span class="hint">You can keep up to {max} rules.</span>{/if}
    </div>
    {#if draft}
      <form onsubmit={submit}>
        <fieldset disabled={busy}>
          <legend>{editing === undefined ? 'New rule' : `Edit rule ${editing + 1}`}</legend>
          <p class="hint">Choose at least one condition. An article must match all of them.</p>
          <label class="field">Match feed<select class="input" bind:this={first} bind:value={draft.subscription_id}>
            <option value={null}>All feeds and newsletters</option>
            {#if missing}<option value={draft.subscription_id}>Unavailable feed</option>{/if}
            {#each subs as sub (sub.id)}<option value={sub.id}>{nameOf(sub)}</option>{/each}
          </select></label>
          <label class="field">Title or excerpt contains<input class="input" maxlength="200" bind:value={draft.phrase} /></label>
          <label class="field">Author contains<input class="input" maxlength="200" bind:value={draft.author} /></label>
          <div class="row">
            <label class="field">Move to<select class="input" bind:value={draft.location}>
              <option value={null}>No move</option>
              {#each Object.entries(destinations) as [key, label]}<option value={key}>{label}</option>{/each}
            </select></label>
            <label class="field">Add tag<input class="input" maxlength="64" bind:value={draft.tag} /></label>
          </div>
          <label class="seen"><input type="checkbox" bind:checked={draft.mark_seen} />Mark as seen</label>
          <div class="row">
            <button class="btn primary" type="submit" disabled={conflict || !ready}>{busy ? 'Saving…' : 'Save rule'}</button>
            <button class="btn" type="button" onclick={cancel}>Cancel</button>
          </div>
        </fieldset>
      </form>
    {/if}
  {/if}
  {#if message}<p role="status">{message}</p>{/if}
  {#if problem}<p role="alert" class="problem">{problem}</p>{/if}
  {#if conflict}<div><button class="btn" disabled={busy} onclick={load}>Reload rules</button></div>{/if}
</section>

<style>
  section, fieldset { grid-template-columns: minmax(0, 1fr); }
  fieldset { display: grid; gap: 0.7rem; border: 0; padding: 0; margin: 0; min-width: 0; }
  legend { padding: 0; margin-bottom: 0.5rem; font-weight: 600; }
  ol { padding-left: 1.35rem; }
  li { list-style: decimal; padding: 0.6rem 0; border-bottom: 1px solid var(--rule); overflow-wrap: anywhere; }
  li .row { margin-top: 0.4rem; }
  .seen { display: flex; gap: 0.6rem; align-items: center; min-height: 2.75rem; }
</style>
