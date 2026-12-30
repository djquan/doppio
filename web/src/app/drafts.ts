import { COLORS, type Highlight } from '../api/types.ts';
import { same } from '../lib/same.ts';

/**
 * A note being typed. A page that is closing cannot finish a write to IndexedDB, but localStorage is
 * written at once. So the note waits here until it is stored, also across a restart.
 */
export interface Draft {
  /** The highlight it belongs to. */
  id: string;
  from: string;
  to: string;
  /** Optional on drafts written before passage recovery. */
  passage?: Pick<Highlight, 'document_id' | 'quote' | 'color' | 'tags'>;
}

export type HeldDraft = Draft | { id: string; damaged: string };

const prefix = (user: string) => `doppio.draft.${user}.`;

function isDraft(value: unknown, id: string): value is Draft {
  if (!value || typeof value !== 'object' || !('id' in value) || value.id !== id ||
      !('from' in value) || typeof value.from !== 'string' || !('to' in value) || typeof value.to !== 'string' || 'damaged' in value) return false;
  if (!('passage' in value)) return Object.keys(value).length === 3;
  const p = value.passage;
  return Object.keys(value).length === 4 && !!p && typeof p === 'object' && Object.keys(p).length === 4 &&
    'document_id' in p && typeof p.document_id === 'string' &&
    'quote' in p && typeof p.quote === 'string' && 'color' in p && COLORS.some((ink) => ink === p.color) &&
    'tags' in p && Array.isArray(p.tags) && p.tags.every((t) => typeof t === 'string');
}

function read(user: string, id: string): HeldDraft | null {
  const raw = localStorage.getItem(prefix(user) + id);
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (isDraft(value, id)) return value;
  } catch {
    // Offer the raw text locally. Never attach an unreadable draft to a highlight.
  }
  return { id, damaged: raw };
}

export function holdDraft(user: string, draft: Draft): void {
  try {
    localStorage.setItem(prefix(user) + draft.id, JSON.stringify(draft));
  } catch (e) {
    // Storage is full. The ordinary save, which comes next, may still work.
    console.error('the note being typed could not be kept aside', e);
  }
}

export function draftOf(user: string, id: string): Draft | null {
  const held = read(user, id);
  return held && 'to' in held ? held : null;
}

/** An older editor, save or clipboard operation must not remove another tab's revision. */
export function releaseDraft(user: string, draft: HeldDraft): void {
  if (same(read(user, draft.id), draft)) localStorage.removeItem(prefix(user) + draft.id);
}

export const draftsOf = (user: string): HeldDraft[] =>
  Object.keys(localStorage)
    .filter((key) => key.startsWith(prefix(user)))
    .flatMap((key) => read(user, key.slice(prefix(user).length)) ?? []);
