import { draftOf, draftsOf, releaseDraft, type Draft } from '../app/drafts.ts';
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

/** Say that a note was not stored, and keep it for the next start unless its highlight is gone. */
export function setAside(user: string, draft: Draft, { problem, gone }: Pick<Outcome, 'problem' | 'gone'>): void {
  if (gone) releaseDraft(user, draft);
  offerNote(`The note was not saved. ${problem}`, draft.to, () => releaseDraft(user, draft));
}

/** Store the notes that were still waiting when the app was last closed. */
export async function storeDrafts(user: string): Promise<void> {
  for (const draft of draftsOf(user)) {
    const outcome = await storeNote(user, draft);
    // An open editor may have replaced it meanwhile.
    const current = draftOf(user, draft.id);
    if (current?.from !== draft.from || current.to !== draft.to) continue;
    if (outcome.problem) setAside(user, draft, outcome);
    else releaseDraft(user, draft);
  }
}
