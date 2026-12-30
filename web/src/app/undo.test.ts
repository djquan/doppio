import { beforeEach, describe, expect, it } from 'vitest';
import { toasts } from './toasts.ts';
import { forgetUndo, inTurn, sayUndoable, undoLast, type Undone } from './undo.ts';

const said = () => toasts.get().map((t) => t.text);
const settled = () => new Promise((ok) => setTimeout(ok));

describe('undo', () => {
  let undone: string[];
  const change = (name: string, result: () => Undone = () => 'done') =>
    sayUndoable(`${name} made.`, async () => {
      if (result() === 'done') undone.push(name);
      return result();
    });
  beforeEach(() => {
    undone = [];
    toasts.set([]);
    forgetUndo();
  });

  it('takes back the last change first', async () => {
    change('one');
    change('two');
    await undoLast();
    await undoLast();
    expect(undone).toEqual(['two', 'one']);
    await undoLast();
    expect(said()).toEqual(['Nothing to undo.']);
  });
  it('shows one message, and its button is for the newest change', async () => {
    change('one');
    change('two');
    expect(said()).toEqual(['two made.']);
    await undoLast();
    expect(toasts.get().map((t) => t.action?.label)).toEqual(['Undo one more']);
    await undoLast();
    expect(toasts.get().map((t) => t.action)).toEqual([undefined]);
  });
  it('takes back a change once, however often the button is pressed', async () => {
    change('one');
    const { run } = toasts.get()[0]!.action!;
    run();
    run();
    await settled();
    expect(undone).toEqual(['one']);
  });
  it('keeps a change that could not be taken back', async () => {
    let result: Undone = 'failed';
    change('one', () => result);
    await undoLast();
    expect(undone).toEqual([]);
    result = 'done';
    await undoLast();
    expect(undone).toEqual(['one']);
  });
  it.each(['failed', 'done'] as const)('leaves the next account alone when an old undo finishes with %s', async (result) => {
    change('old');
    sayUndoable('Waiting.', async () => {
      await settled();
      forgetUndo();
      toasts.set([]);
      change('new');
      return result;
    });
    await undoLast();
    expect(said()).toEqual(['new made.']);
    await undoLast();
    expect(undone).toEqual(['new']);
    await undoLast();
    expect(said()).toEqual(['Nothing to undo.']);
  });

  it('discards an undo key press queued before signing out', async () => {
    change('old');
    const pending = undoLast();
    forgetUndo();
    change('new');
    await pending;
    expect(undone).toEqual([]);
    expect(said()).toEqual(['new made.']);
  });
  it('says so and goes on when something newer was done since', async () => {
    change('one');
    change('two', () => 'changed');
    await undoLast();
    expect(said()).toEqual(['That was changed again since, so it stays as it is.']);
    await undoLast();
    expect(undone).toEqual(['one']);
  });
  it('remembers the last fifty', async () => {
    for (let i = 1; i <= 60; i++) change(String(i));
    for (let i = 1; i <= 60; i++) await undoLast();
    expect(undone).toHaveLength(50);
    expect(undone.at(-1)).toBe('11');
  });
  it('waits for a change that is still being stored', async () => {
    change('one');
    void inTurn(async () => {
      await settled();
      change('two');
    });
    await Promise.all([undoLast(), undoLast()]);
    expect(undone).toEqual(['two', 'one']);
  });
  it('goes on after a change that failed', async () => {
    change('one');
    await expect(inTurn(() => Promise.reject(new Error('full')))).rejects.toThrow('full');
    await undoLast();
    expect(undone).toEqual(['one']);
  });
});
