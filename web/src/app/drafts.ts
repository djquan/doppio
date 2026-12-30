/**
 * A note being typed. A page that is closing cannot finish a write to IndexedDB, but localStorage is
 * written at once. So the note waits here until it is stored, also across a restart.
 */
export interface Draft {
  /** The highlight it belongs to. */
  id: string;
  from: string;
  to: string;
}

const prefix = (user: string) => `doppio.draft.${user}.`;
const read = (key: string) => JSON.parse(localStorage.getItem(key) ?? 'null') as Draft | null;

export function holdDraft(user: string, draft: Draft): void {
  try {
    localStorage.setItem(prefix(user) + draft.id, JSON.stringify(draft));
  } catch (e) {
    // Storage is full. The ordinary save, which comes next, may still work.
    console.error('the note being typed could not be kept aside', e);
  }
}

export const draftOf = (user: string, id: string): Draft | null => read(prefix(user) + id);
const dropDraft = (user: string, id: string): void => localStorage.removeItem(prefix(user) + id);

/** An older editor, save or clipboard operation must not remove another tab's revision. */
export function releaseDraft(user: string, draft: Draft): void {
  const current = draftOf(user, draft.id);
  if (current?.from === draft.from && current.to === draft.to) dropDraft(user, draft.id);
}

export const draftsOf = (user: string): Draft[] =>
  Object.keys(localStorage)
    .filter((key) => key.startsWith(prefix(user)))
    .flatMap((key) => read(key) ?? []);

export function dropDrafts(user: string): void {
  for (const { id } of draftsOf(user)) dropDraft(user, id);
}
