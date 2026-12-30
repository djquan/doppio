import { dismiss, toast, type Toast } from './toasts.ts';

/** 'changed' means that something newer was done since, so there is nothing left to take back. */
export type Undone = 'done' | 'changed' | 'failed';
type Undo = () => Promise<Undone>;

const LIMIT = 50;
let done: Undo[] = [];
let shown = 0;
let generation = 0;

let last: Promise<unknown> = Promise.resolve();
/** Changes that can be undone, and undoing them, happen one after the other in the order of the key presses. */
export function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const mine = last.then(work);
  last = mine.catch(() => {});
  return mine;
}

/** One message at a time, so a button for undo always means the newest change. */
function say(text: string, action?: Toast['action']): void {
  dismiss(shown);
  shown = toast(text, action);
}

/** Say what was done. The person can take it back from the message, or later with the key for undo. */
export function sayUndoable(said: string, undo: Undo): void {
  done = [...done.slice(1 - LIMIT), undo];
  say(said, { label: 'Undo', run: () => void inTurn(() => takeBack(undo)) });
}

/** Say that something was done for good. The key for undo must not take back an older change in its place. */
export function sayFinal(said: string): void {
  forgetUndo();
  say(said);
}

async function takeBack(undo: Undo): Promise<void> {
  if (!done.includes(undo)) return;
  const all = done;
  const remaining = done.filter((u) => u !== undo);
  done = remaining;
  const result = await undo();
  // Signing out can discard the entire history while the write is running.
  if (done !== remaining) return;
  if (result === 'failed') {
    done = all;
    return;
  }
  const before = done.at(-1);
  const text = result === 'done' ? 'Undone.' : 'That was changed again since, so it stays as it is.';
  say(text, before && { label: 'Undo one more', run: () => void inTurn(() => takeBack(before)) });
}

export function undoLast(): Promise<void> {
  const requested = generation;
  return inTurn(async () => {
    if (requested !== generation) return;
    const newest = done.at(-1);
    if (newest) await takeBack(newest);
    else say('Nothing to undo.');
  });
}

export function forgetUndo(): void {
  generation++;
  done = [];
}
