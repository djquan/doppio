import type { HighlightColor } from '../../src/api/types.ts';
import { tooLong } from '../../src/lib/limits.ts';
import { uuidv7 } from '../../src/lib/uuid.ts';
import { ask, type Answer, type PageAnswers, type PageHighlight, type PageMessage, type Refusal } from '../messages.ts';

/**
 * A highlight as the person wants it, and what is known to be in Doppio. Saving sends the
 * difference, so it can be done again at any time.
 */
export interface Mark {
  slot: string;
  revision: number;
  sending: boolean;
  id: string;
  /** The address of the page it was made on, which says which document it goes to. */
  readonly address: string;
  readonly quote: string;
  readonly around: PageHighlight['around'];
  readonly at: number;
  color: HighlightColor;
  /** When the person chose the color. The server keeps the later of two changes. */
  colorAt: number;
  note: string;
  /** Null until Doppio said that it has it. */
  kept: PageHighlight | null;
  /** The stored note that `note` started from. */
  from: string;
  /** What the person wants done with it. It is `deleted` once Doppio has done that. */
  fate: 'keep' | 'delete' | 'deleted';
  /** Why the last try failed. */
  problem: Refusal | null;
  /** A try is taking so long that the person should know. */
  late: boolean;
  /** The note was changed elsewhere too and holds both texts, which the person was not told yet. */
  merged: boolean;
  /** Its words on the page while they are there, and what they were. */
  range: Range | null;
  words: string;
}

type New = Pick<Mark, 'address' | 'quote' | 'around' | 'color'>;
export const newMark = (of: New, at = Date.now()): Mark => ({ ...of, slot: uuidv7(), revision: 0, sending: false, id: uuidv7(), at, colorAt: at, note: '', kept: null, from: '', fate: 'keep', problem: null, late: false, merged: false, range: null, words: '' });
export const markOf = (address: string, { quote, around, color, ...h }: PageHighlight): Mark => ({
  ...newMark({ address, quote, around, color }),
  id: h.id,
  note: h.note,
  from: h.note,
  kept: { quote, around, color, ...h },
});

export function recolor(mark: Mark, color: HighlightColor): void {
  mark.color = color;
  mark.colorAt = Math.max(Date.now(), mark.colorAt + 1);
}

/** Ids that Doppio deleted. A list that was on its way may still have them. */
export const gone = new Set<string>();

/** Nothing is left to send. */
export const isStored = (mark: Mark) => !mark.sending && (mark.fate === 'deleted' || (mark.fate === 'keep' && !!mark.kept && mark.color === mark.kept.color && mark.note === mark.from));

/** Take over what Doppio has, except where the person wants something else by now. */
export function follow(mark: Mark, now: PageHighlight): void {
  if (!mark.kept || mark.color === mark.kept.color) mark.color = now.color;
  if (mark.note === mark.from) mark.note = mark.from = now.note;
  mark.kept = now;
}

export function wordsFor(refusal: Refusal): string {
  switch (refusal.why) {
    case 'unreachable':
      return 'Doppio does not answer.';
    case 'signed-out':
      return 'Doppio does not accept the token any more. Connect again in the settings of the extension.';
    case 'read-only':
      return 'The extension has a read-only token. Connect it with one that has full access, in the settings of the extension.';
    case 'not-connected':
      return 'The extension is not connected to a Doppio.';
    case 'no-page':
    case 'too-early':
    case 'not-a-page':
      return 'Press the Doppio button in the toolbar, and then try again.';
    case 'cut-off':
      return 'The extension was updated before that.';
    case 'gone':
      return 'It was deleted in Doppio.';
    case 'refused':
      return refusal.message;
  }
}

/** Chrome can end the worker before it answers, and an update of the extension cuts this script off. */
export async function request<M extends PageMessage>(message: M): Promise<Answer<PageAnswers[M['kind']]>> {
  try {
    const answer = await ask(message);
    if (answer) return answer;
  } catch {}
  return chrome.runtime?.id ? { ok: false, why: 'refused', message: 'The browser stopped it before it was done.' } : { ok: false, why: 'cut-off', message: '' };
}

/** Send the whole edit immediately. Closing the tab cannot interrupt a later step in the worker. */
export async function store(mark: Mark): Promise<boolean | null> {
  const { address, slot, id, at, quote, around, color, colorAt, note, from } = mark;
  const revision = ++mark.revision;
  const remove = mark.fate === 'delete';
  const long = !remove && note !== from && tooLong('note', note);
  if (long) {
    mark.sending = false;
    mark.problem = { ok: false, why: 'refused', message: long };
    return false;
  }
  mark.sending = true;
  const result = await request({
    kind: 'store', address,
    edit: { slot, revision, id, at, quote, around, color, colorAt, previousColor: mark.kept?.color ?? null, note, from, remove },
  });
  if (mark.revision !== revision) return null;
  mark.sending = false;
  if (!result.ok) {
    mark.problem = note === mark.note ? result : { ...result, queued: false };
    return false;
  }
  mark.problem = null;
  const kept = result.highlight;
  if (!kept) mark.fate = 'deleted';
  else {
    if (kept.id !== id) {
      gone.add(id);
      mark.id = kept.id;
      mark.slot = uuidv7();
    }
    if (color === mark.color) mark.color = kept.color;
    if (note !== from && note !== kept.note) mark.merged = true;
    if (mark.note === note) mark.note = mark.from = kept.note;
    else if (note !== from) mark.from = note;
    mark.kept = kept;
  }
  return true;
}
