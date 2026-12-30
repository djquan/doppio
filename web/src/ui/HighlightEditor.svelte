<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { innerHeight, innerWidth } from 'svelte/reactivity/window';
  import type { Highlight, HighlightColor } from '../api/types.ts';
  import { COLORS } from '../api/types.ts';
  import { draftKey, draftOf, holdDraft, releaseDraft, startWriting, type Draft } from '../app/drafts.ts';
  import { live } from '../app/live.svelte.ts';
  import { allTags } from '../replica/queries.ts';
  import { rememberInk } from '../app/prefs.ts';
  import { app } from '../app/session.svelte.ts';
  import { toast } from '../app/toasts.ts';
  import { asText } from '../lib/highlight.ts';
  import { tooLong } from '../lib/limits.ts';
  import { change } from './change.ts';
  import { deleteHighlight } from './triage.ts';
  import { pressOutside } from './outside.ts';
  import { layout } from '../app/layout.svelte.ts';
  import Icon from './Icon.svelte';
  import { setAside, storeNote } from './noteDraft.ts';
  import TagEditor from './TagEditor.svelte';

  interface Props {
    highlight: Highlight;
    /** Where on screen the passage is, so the editor can sit beside it. */
    anchor: DOMRect | null;
    focusNote?: boolean;
    onclose: () => void;
  }
  /** One editor belongs to one highlight for its whole life. */
  let { highlight, anchor, focusNote = false, onclose }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { id } = highlight;
  const user = app.user!.id;
  const owner = app.replica!;
  const writing = startWriting();
  let tagging = $state(false);
  const tags = live(() => tagging, async (r, on) => (on ? allTags(r.db) : []), [] as string[]);
  /** What was typed here before and could not be stored. */
  const held = draftOf(user, id);
  let ownDraft = held;
  // When a remote deletion closes the editor its parent has already lost the row.
  let latest = untrack(() => highlight);
  const draft = (): Draft => {
    const { document_id, quote, color, tags } = latest;
    return { id, from, to: note, passage: { document_id, quote, color, tags: [...tags] } };
  };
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
  let unprotected = $state(false);
  const problem = $derived([over() || failed, unprotected && 'Could not keep a draft on this device. Copy your note before leaving.'].filter(Boolean).join(' '));
  const KEPT_BOTH = 'This note was also changed on another device. Both texts are kept.';

  // Follow the note while nothing was typed.
  // svelte-ignore state_referenced_locally
  let last = highlight.note;
  $effect(() => {
    latest = highlight;
    const now = latest.note;
    if (now === last) return;
    last = now;
    if (untrack(() => note === from)) note = from = now;
  });

  /** Hold what is not stored yet, where a page that closes cannot lose it. */
  function hold(typing = false) {
    if (!owner.open || app.replica !== owner) return;
    unprotected = false;
    if (deleted || note === from) {
      if (ownDraft) releaseDraft(user, ownDraft);
      ownDraft = null;
    } else {
      const next = draft();
      if (typing && writing) next.writer = writing.writer;
      if (!holdDraft(user, next)) {
        unprotected = true;
        return;
      }
      if (ownDraft && draftKey(ownDraft) !== draftKey(next)) releaseDraft(user, ownDraft);
      ownDraft = next;
    }
  }

  function typeNote(text: string) {
    note = text;
    failed = '';
    if (writing) hold(true);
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
      hold(ok);
      return ok;
    });
    return saving;
  }

  async function close() {
    if (!(await saveNote())) return;
    root?.close();
  }

  async function paint(color: HighlightColor) {
    rememberInk(color);
    failed = await change((m) => m.editHighlight(id, { color }));
    if (failed) root!.querySelector<HTMLInputElement>(`[data-ink="${highlight.color}"]`)!.checked = true;
  }

  async function remove() {
    if (!await saveNote()) return;
    failed = await deleteHighlight(id, 'Highlight deleted.');
    if (failed) return;
    deleted = true;
    root?.close();
  }

  onMount(() => {
    root!.showModal();
    (focusNote ? area : root!.querySelector<HTMLElement>(':checked'))?.focus();
    const leaving = () => {
      hold(!over());
      void saveNote();
    };
    const hidden = () => void (document.visibilityState === 'hidden' && leaving());
    document.addEventListener('visibilitychange', hidden);
    addEventListener('pagehide', leaving);
    return () => {
      // A route change removes pagehide while an earlier save can still be waiting on IndexedDB.
      hold(!over());
      document.removeEventListener('visibilitychange', hidden);
      removeEventListener('pagehide', leaving);
      void saveNote().then((ok) => {
        if (!ok) void setAside(user, unprotected ? draft() : ownDraft ?? draft(), { problem: over() || failed, gone });
        else if (keptBoth) toast(KEPT_BOTH);
      }).finally(() => writing?.finish());
    };
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(asText({ quote: highlight.quote, note }));
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      area?.focus();
    }
  }

  const pos = $derived.by(() => {
    if (layout.nav === 'tabs') return null;
    const width = innerWidth.current!;
    const height = innerHeight.current!;
    const w = 340;
    if (!anchor || anchor.top >= height || anchor.bottom <= 0 || anchor.left >= width || anchor.right <= 0) return { left: (width - w) / 2, w, top: '12dvh', bottom: 'auto', max: '80dvh' };
    const left = Math.min(Math.max(12, anchor.left + anchor.width / 2 - w / 2), width - w - 12);
    // Next to the words and never on them, unless the window is too low for that.
    const [above, below] = [anchor.top - 22, height - anchor.bottom - 22];
    if (below >= 380 || (below >= 300 && below >= above)) return { left, w, top: `${Math.max(12, anchor.bottom + 10)}px`, bottom: 'auto', max: `${below}px` };
    if (above >= 300) return { left, w, top: 'auto', bottom: `${height - anchor.top + 10}px`, max: `${above}px` };
    return { left, w, top: '12px', bottom: 'auto', max: 'calc(100dvh - 24px)' };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    void close();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={root} class={['editor', pos ? 'float' : 'sheet']} aria-label="Edit highlight" {onkeydown} {onclose} oncancel={(e) => (e.preventDefault(), close())} {@attach pressOutside(close)} style:left={pos ? `${pos.left}px` : null} style:width={pos ? `${pos.w}px` : null} style:top={pos?.top} style:bottom={pos?.bottom} style:max-height={pos?.max}>
  <div class="fields">
    {#if highlight.quote}<blockquote>{highlight.quote.length > 160 ? highlight.quote.slice(0, 160) + '…' : highlight.quote}</blockquote>{/if}
    <div class="inks" role="radiogroup" aria-label="Color">
      {#each COLORS as c (c)}
        <input type="radio" name="ink" class="swatch" data-ink={c} aria-label={c} checked={highlight.color === c} onchange={() => paint(c)} />
      {/each}
    </div>
    <label class="field">
      <span>Note</span>
      <textarea class="input" bind:this={area} value={note} onblur={saveNote} oninput={(event) => typeNote(event.currentTarget.value)} placeholder="Why this matters"></textarea>
    </label>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    {#if keptBoth}<p class="hint" role="status">{KEPT_BOTH}</p>{/if}
    <div class="field">
      <span>Tags</span>
      <TagEditor bind:asked={tagging} tags={highlight.tags} suggestions={tags.value} label="Highlight tags" onchange={(tags) => change((m) => m.editHighlight(id, { before: highlight.tags, tags }))} />
    </div>
  </div>
  <div class="row">
    <button type="button" class="btn small" onclick={copy}><Icon name="copy" size={18} />{copied ? 'Copied' : 'Copy'}</button>
    <button type="button" class="btn small" onclick={remove}><Icon name="trash" size={18} />Delete</button>
    <button type="button" class="btn small primary done" onclick={close}>Done</button>
  </div>
</dialog>

<style>
  .editor { position: fixed; margin: 0; color: inherit; background: var(--raise); border: 1px solid var(--rule); box-shadow: 0 14px 40px rgb(0 0 0 / 0.22); padding: 0.9rem 1rem 1rem; gap: 0.8rem; max-height: 80dvh; overflow: hidden; }
  .editor[open] { display: grid; grid-template-rows: minmax(0, 1fr) auto; }
  .fields { display: grid; gap: inherit; overflow-y: auto; overscroll-behavior: contain; padding: 0.65rem; margin: -0.65rem; }
  @media (max-height: 30rem) {
    .editor { gap: 0.55rem; padding-block: 0.7rem; }
    .fields { margin-block: -0.4rem; padding-block: 0.4rem; }
    textarea.input { min-height: 3.75rem; }
  }
  .editor::backdrop { background: none; }
  .float { border-radius: 0.7rem; }
  .sheet { inset: auto 0 0; width: 100%; max-width: none; border-radius: 1rem 1rem 0 0; padding: 0.9rem calc(1rem + var(--safe-r)) calc(1rem + var(--safe-b)) calc(1rem + var(--safe-l)); animation: up 0.18s ease-out; }
  @keyframes up { from { transform: translateY(24px); opacity: 0; } }
  blockquote { font-family: var(--font-read); font-style: italic; font-size: 0.95rem; color: var(--steel); border-left: 3px solid var(--rule); padding-left: 0.7rem; }
  .inks { display: flex; gap: 0.5rem; }
  .swatch { appearance: none; margin: 0; cursor: pointer; width: 2.75rem; height: 2.75rem; border-radius: 50%; background: var(--ink-solid); box-shadow: inset 0 0 0 1.5px var(--steel); }
  .swatch:checked { box-shadow: inset 0 0 0 2px var(--ink), 0 0 0 3px var(--ground), 0 0 0 5px var(--ink); }
  .swatch:focus-visible { outline-offset: 6px; }
  .row { display: flex; gap: 0.5rem; align-items: center; }
  .done { margin-left: auto; }
</style>
