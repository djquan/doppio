import { draftKey, draftOf, draftsOf, holdDraft, releaseDraft, resumeDraft, type Draft, type HeldDraft } from '../app/drafts.ts';
import { same } from '../lib/same.ts';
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
    await resumeDraft(user, draft, async () => {
      if ('damaged' in draft) return setAside(user, draft, { problem: 'This device could not read the draft.', gone: true });
      const outcome = await storeNote(user, draft);
      if (!same(draftOf(user, draftKey(draft)), draft)) return;
      if (!outcome.problem) return releaseDraft(user, draft);
      if (draft.writer && !outcome.gone && app.replica?.userId === user && app.replica.open && !draftOf(user, draft.id)) {
        const { writer, ...editable } = draft;
        if (holdDraft(user, editable)) {
          releaseDraft(user, draft);
          return setAside(user, editable, outcome);
        }
      }
      await setAside(user, draft, outcome);
    });
  }
}
