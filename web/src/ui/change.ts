import { app } from '../app/session.svelte.ts';
import { toast, type Toast } from '../app/toasts.ts';
import { Refused, type Mutations } from '../sync/mutations.ts';

export const SIGNED_OUT = 'You are signed out, so that was not saved.';

function reason(e: unknown): string {
  if (e instanceof Refused) return e.message;
  console.error('a change was not stored', e);
  return (e as Error | null)?.name === 'QuotaExceededError'
    ? 'There is no room left on this device, so that was not saved. Free up some space and try again.'
    : 'That could not be saved on this device. Try again, or reload the page.';
}

/**
 * Every change a person makes goes through here. It resolves once the change is stored on this
 * device, to an empty string, or to what went wrong in words to show next to what was typed.
 */
export async function change(write: (m: Mutations) => Promise<unknown>): Promise<string> {
  try {
    if (!app.mutations) return SIGNED_OUT;
    await write(app.mutations);
    return '';
  } catch (e) {
    return reason(e);
  }
}

/** For a change with no field of its own: says in a message that it was made, or why not. */
export async function changeAndSay(write: (m: Mutations) => Promise<unknown>, said = '', action?: Toast['action']): Promise<boolean> {
  const problem = await change(write);
  if (problem) toast(problem);
  else if (said) toast(said, action);
  return !problem;
}
