import { draftOf, draftsOf, releaseDraft, type Draft, type HeldDraft } from '../app/drafts.ts';
import { app } from '../app/session.svelte.ts';
import { offerNote } from '../app/toasts.ts';
import { HighlightGone } from '../sync/mutations.ts';
import { change, SIGNED_OUT } from './change.ts';

export interface Outcome {
  /** Why it was not stored, in words for the person, or an empty string. */
  problem: string;
  /** The note as stored, which holds another device's text too if there was one. */
  stored: string;
  /** The highlight was deleted, so trying again is no use. */
  gone: boolean;
}

/** Store a note in the library of the person who typed it, who may have signed out since. */
export async function storeNote(user: string, { id, from, to }: Draft): Promise<Outcome> {
  let stored = to;
  let gone = false;
  if (app.user?.id !== user) return { problem: SIGNED_OUT, stored, gone };
  const problem = await change(async (m) => {
    try {
      stored = await m.editNote(id, from, to);
    } catch (e) {
      gone = e instanceof HighlightGone;
      throw e;
    }
  });
  return { problem, stored, gone };
}

/** Never discard the last copy while its recovery write is still pending. */
export async function setAside(user: string, draft: HeldDraft, { problem, gone }: Pick<Outcome, 'problem' | 'gone'>): Promise<void> {
  const replica = app.replica;
  if (replica?.userId !== user || !replica.open) return;
  const text = 'damaged' in draft ? draft.damaged : draft.to;
  if (gone && !text) return releaseDraft(user, draft);
  if (gone) {
    try {
      const { recoverNote } = await import('../replica/recovery.ts');
      if (await recoverNote(replica.db, text, 'damaged' in draft ? undefined : draft.passage)) {
        releaseDraft(user, draft);
        replica.bus.emit(['recovered']);
        problem += ' A local copy is in Settings > Account > Recovered highlights.';
      } else problem += ' Copy the note to keep the text.';
    } catch {
      problem += ' Could not keep a local copy. Check the free space on this device.';
    }
  }
  if (replica === app.replica && replica.open) {
    offerNote(`The note was not saved. ${problem}`, text, () => releaseDraft(user, draft));
  }
}

/** Store the notes that were still waiting when the app was last closed. */
export async function storeDrafts(user: string): Promise<void> {
  for (const draft of draftsOf(user)) {
    if ('damaged' in draft) {
      await setAside(user, draft, { problem: 'This device could not read the draft.', gone: true });
      continue;
    }
    const outcome = await storeNote(user, draft);
    // An open editor may have replaced it meanwhile.
    const current = draftOf(user, draft.id);
    if (current?.from !== draft.from || current.to !== draft.to) continue;
    if (outcome.problem) await setAside(user, draft, outcome);
    else releaseDraft(user, draft);
  }
}
