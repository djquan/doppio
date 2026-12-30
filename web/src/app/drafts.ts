import { COLORS, type Highlight } from '../api/types.ts';
import { same } from '../lib/same.ts';
import { uuidv7 } from '../lib/uuid.ts';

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
  /** While typing, each open editor owns a separate slot. */
  writer?: string;
}

export type HeldDraft = Draft | { id: string; damaged: string };

const prefix = (user: string) => `doppio.draft.${user}.`;
export const draftKey = (draft: HeldDraft) => 'writer' in draft && draft.writer ? `${draft.id}.${draft.writer}` : draft.id;

function isDraft(value: unknown): value is Draft {
  if (!value || typeof value !== 'object' || !('id' in value) || typeof value.id !== 'string' ||
      !('from' in value) || typeof value.from !== 'string' || !('to' in value) || typeof value.to !== 'string' || 'damaged' in value) return false;
  if ('writer' in value && (typeof value.writer !== 'string' || !value.writer)) return false;
  const fields = 'writer' in value ? 4 : 3;
  if (!('passage' in value)) return Object.keys(value).length === fields;
  const p = value.passage;
  return Object.keys(value).length === fields + 1 && !!p && typeof p === 'object' && Object.keys(p).length === 4 &&
    'document_id' in p && typeof p.document_id === 'string' &&
    'quote' in p && typeof p.quote === 'string' && 'color' in p && COLORS.some((ink) => ink === p.color) &&
    'tags' in p && Array.isArray(p.tags) && p.tags.every((t) => typeof t === 'string');
}

function read(user: string, id: string): HeldDraft | null {
  const raw = localStorage.getItem(prefix(user) + id);
  if (raw === null) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (isDraft(value) && draftKey(value) === id) return value;
  } catch {
    // Offer the raw text locally. Never attach an unreadable draft to a highlight.
  }
  return { id, damaged: raw };
}

export function holdDraft(user: string, draft: Draft): boolean {
  try {
    localStorage.setItem(prefix(user) + draftKey(draft), JSON.stringify(draft));
    return true;
  } catch {
    // Storage is full. The ordinary save, which comes next, may still work.
    return false;
  }
}

export function draftOf(user: string, id: string): Draft | null {
  const held = read(user, id);
  return held && 'to' in held ? held : null;
}

/** An older editor, save or clipboard operation must not remove another tab's revision. */
export function releaseDraft(user: string, draft: HeldDraft): void {
  const key = draftKey(draft);
  if (same(read(user, key), draft)) localStorage.removeItem(prefix(user) + key);
}

export const draftsOf = (user: string): HeldDraft[] =>
  Object.keys(localStorage)
    .filter((key) => key.startsWith(prefix(user)))
    .flatMap((key) => read(user, key.slice(prefix(user).length)) ?? []);

/** A crashed tab releases the lock even if it never gets a pagehide event. */
export function startWriting() {
  if (!navigator.locks) return null;
  const writer = uuidv7();
  let finish!: () => void;
  const done = new Promise<void>((resolve) => { finish = resolve; });
  void navigator.locks.request(`doppio-note-${writer}`, () => done);
  return { writer, finish };
}

/** A new tab must not submit what someone is still typing in another. */
export async function resumeDraft(user: string, draft: HeldDraft, save: () => Promise<void>): Promise<void> {
  const resume = async () => {
    if (same(read(user, draftKey(draft)), draft)) await save();
  };
  if (!('writer' in draft) || !draft.writer || !navigator.locks) return resume();
  await navigator.locks.request(`doppio-note-${draft.writer}`, { ifAvailable: true }, async (lock) => {
    if (lock) await resume();
  });
}
