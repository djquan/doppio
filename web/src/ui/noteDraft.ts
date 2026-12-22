import { app } from '../app/session.svelte.ts';
import { toast } from '../app/toasts.ts';
import { change } from './change.ts';

/**
 * A page that is closing cannot finish a write to IndexedDB, but localStorage is written at once.
 * So the note being typed waits here until it is stored, or until the app opens again.
 */
interface NoteDraft {
  id: string;
  from: string;
  to: string;
}

const key = () => `doppio.draft.${app.user?.id}`;

export const holdDraft = (draft: NoteDraft) => localStorage.setItem(key(), JSON.stringify(draft));
export const dropDraft = () => localStorage.removeItem(key());

export function sayNotSaved(note: string, why: string): void {
  toast(`The note was not saved. ${why}`, {
    label: 'Copy the note',
    run: () => void navigator.clipboard.writeText(note).then(dropDraft, () => toast('Could not copy the note.')),
  });
}

export async function storeDraft(): Promise<void> {
  const held = localStorage.getItem(key());
  if (!held) return;
  const { id, from, to } = JSON.parse(held) as NoteDraft;
  const problem = await change((m) => m.editNote(id, from, to));
  if (problem) sayNotSaved(to, problem);
  else dropDraft();
}
