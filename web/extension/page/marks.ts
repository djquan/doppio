import type { HighlightColor } from '../../src/api/types.ts';
import { tooLong } from '../../src/lib/limits.ts';
import { uuidv7 } from '../../src/lib/uuid.ts';
import { ask, type Answer, type PageAnswers, type PageHighlight, type PageMessage, type Refusal } from '../messages.ts';

/**
 * A highlight as the person wants it, and what is known to be in Doppio. Saving sends the
 * difference, so it can be done again at any time.
 */
export interface Mark {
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
export const newMark = (of: New, at = Date.now()): Mark => ({ ...of, id: uuidv7(), at, colorAt: at, note: '', kept: null, from: '', fate: 'keep', problem: null, late: false, merged: false, range: null, words: '' });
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
export const isStored = (mark: Mark) => mark.fate === 'deleted' || (mark.fate === 'keep' && !!mark.kept && mark.color === mark.kept.color && mark.note === mark.from);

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
      return 'The extension was updated. Copy what you want to keep, and press the Doppio button in the toolbar.';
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

/** The next request that brings Doppio closer to what the person wants. */
async function step(mark: Mark): Promise<Answer<object>> {
  const { id, address, quote, around, color, note, from } = mark;
  if (mark.fate === 'delete') {
    const done = await request({ kind: 'delete', address, id });
    if (done.ok) mark.fate = 'deleted';
    return done;
  }
  if (!mark.kept) {
    const made = await request({ kind: 'highlight', address, id, quote, prefix: around?.prefix ?? '', suffix: around?.suffix ?? '', color, at: mark.at });
    if (!made.ok) return made;
    // This may be a repeat, and then the answer is what was made the first time.
    mark.kept = made.highlight;
    if (mark.note === mark.from) mark.note = mark.from = made.highlight.note;
    return made;
  }
  if (color !== mark.kept.color) {
    const done = await request({ kind: 'color', address, id, color, at: mark.colorAt });
    if (!done.ok) return done;
    if (mark.color === color) mark.color = done.highlight.color;
    mark.kept = done.highlight;
    return done;
  }
  const long = tooLong('note', note);
  if (long) return { ok: false, why: 'refused', message: long };
  const done = await request({ kind: 'note', address, id, note, was: from, at: Date.now() });
  if (done.ok) {
    const stored = done.highlight.note;
    if (stored !== note) mark.merged = true;
    // What was typed during the save does not contain the text from elsewhere.
    if (mark.note === note) mark.note = mark.from = stored;
    else mark.from = note;
    mark.kept = done.highlight;
  }
  return done;
}

const running = new WeakMap<Mark, Promise<boolean>>();

/** Bring what the person wants to Doppio, after what is on its way for this highlight. False when that failed. */
export function store(mark: Mark): Promise<boolean> {
  const work = (running.get(mark) ?? Promise.resolve(true)).then(async () => {
    while (!isStored(mark)) {
      const done = await step(mark);
      if (done.ok) continue;
      if (done.why === 'gone' && mark.note && mark.note !== mark.from) {
        // A note that was typed outlives the deletion of its highlight, as in the app. A deleted id is never taken again.
        gone.add(mark.id);
        Object.assign(mark, { id: uuidv7(), kept: null, from: '' });
        continue;
      }
      mark.problem = done;
      return false;
    }
    mark.problem = null;
    return true;
  });
  running.set(mark, work);
  return work;
}
