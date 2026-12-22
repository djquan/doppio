<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Highlight } from '../api/types.ts';
  import { COLORS } from '../api/types.ts';
  import { draftOf, dropDraft, holdDraft } from '../app/drafts.ts';
  import { rememberInk } from '../app/prefs.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { tooLong } from '../lib/limits.ts';
  import { change } from './change.ts';
  import Icon from './Icon.svelte';
  import { setAside, storeNote } from './noteDraft.ts';
  import TagEditor from './TagEditor.svelte';

  interface Props {
    highlight: Highlight;
    /** Where on screen the passage is, so the editor can sit beside it. */
    anchor: DOMRect | null;
    suggestions: string[];
    focusNote?: boolean;
    onclose: () => void;
  }
  /** One editor belongs to one highlight for its whole life. */
  let { highlight, anchor, suggestions, focusNote = false, onclose }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { id } = highlight;
  const user = app.user!.id;
  /** What was typed here before and could not be stored. */
  const held = draftOf(user, id);
  // svelte-ignore state_referenced_locally
  let note = $state(held?.to ?? highlight.note);
  /** The stored text that `note` started from. */
  // svelte-ignore state_referenced_locally
  let from = $state.raw(held?.from ?? highlight.note);
  let failed = $state('');
  let gone = false;
  let keptBoth = $state(false);
  let deleted = false;
  let root = $state<HTMLDialogElement>();
  let area = $state<HTMLTextAreaElement>();
  let copied = $state(false);

  /** Two texts that were merged may be longer than one may be typed. */
  const over = () => (note === from ? '' : tooLong('note', note));
  const problem = $derived(over() || failed);
  const KEPT_BOTH = 'This note was also changed on another device. Both texts are kept.';

  // Follow the note while nothing was typed.
  // svelte-ignore state_referenced_locally
  let last = highlight.note;
  $effect(() => {
    const now = highlight.note;
    if (now === last) return;
    last = now;
    if (untrack(() => note === from)) note = from = now;
  });

  /** Hold what is not stored yet, where a page that closes cannot lose it. */
  function hold() {
    if (deleted || note === from) dropDraft(user, id);
    else holdDraft(user, { id, from, to: note });
  }

  let saving: Promise<boolean> = Promise.resolve(true);
  /** One save after the other, so each starts from the text the one before it stored. */
  function saveNote(): Promise<boolean> {
    if (!deleted && over()) {
      hold();
      return Promise.resolve(false);
    }
    saving = saving.then(async () => {
      let ok = true;
      if (!deleted && note !== from) {
        const typed = note;
        const outcome = await storeNote(user, { id, from, to: typed });
        failed = outcome.problem;
        gone = outcome.gone;
        ok = !failed;
        if (ok) {
          if (outcome.stored !== typed) keptBoth = true;
          // What was typed during the save does not contain the other device's text.
          if (note === typed) note = from = outcome.stored;
          else from = typed;
        }
      }
      hold();
      return ok;
    });
    return saving;
  }

  async function close() {
    if (!(await saveNote())) return;
    root?.close();
  }

  async function remove() {
    failed = await change((m) => m.deleteHighlight(id));
    if (failed) return;
    deleted = true;
    toast('Highlight deleted.');
    root?.close();
  }

  onMount(() => {
    root!.showModal();
    (focusNote ? area : root!.querySelector<HTMLElement>('[aria-checked="true"]'))?.focus();
    const leaving = () => {
      hold();
      void saveNote();
    };
    const hidden = () => void (document.visibilityState === 'hidden' && leaving());
    document.addEventListener('visibilitychange', hidden);
    addEventListener('pagehide', leaving);
    return () => {
      document.removeEventListener('visibilitychange', hidden);
      removeEventListener('pagehide', leaving);
      void saveNote().then((ok) => {
        if (!ok) setAside(user, { id, from, to: note }, { problem: over() || failed, gone });
        else if (keptBoth) toast(KEPT_BOTH);
      });
    };
  });

  async function copy() {
    const text = note ? `${highlight.quote}\n\n${note}` : highlight.quote;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      area?.focus();
    }
  }

  const pos = $derived.by(() => {
    if (!anchor || innerWidth < 720) return null;
    const w = 340;
    const left = Math.min(Math.max(12, anchor.left + anchor.width / 2 - w / 2), innerWidth - w - 12);
    const below = anchor.bottom + 10;
    const top = below + 330 > innerHeight ? Math.max(12, anchor.top - 340) : below;
    return { left, top, w };
  });

  function outside(e: PointerEvent): boolean {
    const box = root!.getBoundingClientRect();
    return e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    void close();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={root} class={['editor', pos ? 'float' : 'sheet']} aria-label="Edit highlight" {onkeydown} {onclose} oncancel={(e) => (e.preventDefault(), close())} onpointerdown={(e) => e.target === root && outside(e) && close()} style:left={pos ? `${pos.left}px` : null} style:top={pos ? `${pos.top}px` : null} style:width={pos ? `${pos.w}px` : null} style:max-height={pos ? `calc(100dvh - ${pos.top}px - 12px)` : null}>
  <blockquote>{highlight.quote.length > 160 ? highlight.quote.slice(0, 160) + '…' : highlight.quote}</blockquote>
  <div class="inks" role="radiogroup" aria-label="Color">
    {#each COLORS as c (c)}
      <button
        type="button"
        role="radio"
        aria-checked={highlight.color === c}
        aria-label={c}
        data-ink={c}
        class="swatch"
        onclick={async () => {
          rememberInk(c);
          failed = await change((m) => m.editHighlight(id, { color: c }));
        }}
      ></button>
    {/each}
  </div>
  <label class="field">
    <span>Note</span>
    <textarea class="input" bind:this={area} bind:value={note} onblur={saveNote} oninput={() => (failed = '')} placeholder="Why this matters"></textarea>
  </label>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  {#if keptBoth}<p class="hint" role="status">{KEPT_BOTH}</p>{/if}
  <div class="field">
    <span>Tags</span>
    <TagEditor tags={highlight.tags} {suggestions} label="Highlight tags" onchange={(tags) => change((m) => m.editHighlight(id, { tags }))} />
  </div>
  <div class="row">
    <button type="button" class="btn small" onclick={copy}><Icon name="copy" size={18} />{copied ? 'Copied' : 'Copy'}</button>
    <button type="button" class="btn small" onclick={remove}><Icon name="trash" size={18} />Delete</button>
    <button type="button" class="btn small primary done" onclick={close}>Done</button>
  </div>
</dialog>

<style>
  .editor { position: fixed; margin: 0; color: inherit; background: var(--raise); border: 1px solid var(--rule); box-shadow: 0 14px 40px rgb(0 0 0 / 0.22); padding: 0.9rem 1rem 1rem; gap: 0.8rem; max-height: 80dvh; overflow-y: auto; }
  .editor[open] { display: grid; }
  .editor::backdrop { background: none; }
  .float { border-radius: 0.7rem; }
  .sheet { inset: auto 0 0; width: 100%; max-width: none; border-radius: 1rem 1rem 0 0; padding: 0.9rem calc(1rem + var(--safe-r)) calc(1rem + var(--safe-b)) calc(1rem + var(--safe-l)); animation: up 0.18s ease-out; }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  blockquote { font-family: var(--font-read); font-style: italic; font-size: 0.95rem; color: var(--steel); border-left: 3px solid var(--rule); padding-left: 0.7rem; }
  .inks { display: flex; gap: 0.5rem; }
  .swatch { width: 2.75rem; height: 2.75rem; border-radius: 50%; background: var(--ink-solid); box-shadow: inset 0 0 0 1.5px var(--steel); }
  .swatch[aria-checked='true'] { box-shadow: inset 0 0 0 2px var(--ink), 0 0 0 3px var(--ground), 0 0 0 5px var(--ink); }
  .row { display: flex; gap: 0.5rem; align-items: center; }
  .done { margin-left: auto; }
</style>
