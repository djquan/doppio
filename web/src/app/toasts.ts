import { store } from '../lib/store.ts';

export interface Toast {
  id: number;
  text: string;
  action?: { label: string; run: () => void };
}

export const toasts = store<Toast[]>([]);
let next = 1;

export function toast(text: string, action?: Toast['action'], ms = action ? 9000 : 5000): number {
  const id = next++;
  toasts.update((t) => [...t.slice(-2), { id, text, action }]);
  setTimeout(() => dismiss(id), ms);
  return id;
}

/** A message about a note that was not saved. It stays longer, because the text may be nowhere else. */
export function offerNote(text: string, note: string, oncopied = () => {}): void {
  const copy = () => void navigator.clipboard.writeText(note).then(oncopied, () => toast('Could not copy the note.'));
  toast(text, { label: 'Copy the note', run: copy }, 30_000);
}

export function dismiss(id: number): void {
  toasts.update((t) => t.filter((x) => x.id !== id));
}
