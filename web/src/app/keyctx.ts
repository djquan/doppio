import { store } from '../lib/store.ts';
import type { KeyActions } from './keys.ts';

type Offered = Pick<KeyActions, 'list' | 'reader'>;

/** What is on show registers what the keyboard can do there. A list and an article can be on show together. */
export const screenActions = store<Offered>({});

export function offer<K extends keyof Offered>(who: K, actions: NonNullable<Offered[K]>): () => void {
  screenActions.set({ ...screenActions.get(), [who]: actions });
  return () => {
    if (screenActions.get()[who] === actions) screenActions.set({ ...screenActions.get(), [who]: undefined });
  };
}
