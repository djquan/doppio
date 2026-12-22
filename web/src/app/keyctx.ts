import { store } from '../lib/store.ts';
import type { KeyActions } from './keys.ts';

/** The screen on show registers what the keyboard can do there. */
export const screenActions = store<Pick<KeyActions, 'list' | 'reader'>>({});

export function offer(actions: Pick<KeyActions, 'list' | 'reader'>): () => void {
  screenActions.set(actions);
  return () => {
    if (screenActions.get() === actions) screenActions.set({});
  };
}

const focusMemory = new Map<string, string>();
export const rememberFocus = (screen: string, id: string) => void focusMemory.set(screen, id);
export const recallFocus = (screen: string) => focusMemory.get(screen);
