import { store } from '../lib/store.ts';
import type { KeyActions } from './keys.ts';

type Offered = Pick<KeyActions, 'list' | 'reader' | 'review'>;

/** What is on show registers what the keyboard can do there. An article can be on show together with a list or the review. */
export const screenActions = store<Offered>({});

export function offer<K extends keyof Offered>(who: K, actions: NonNullable<Offered[K]>): () => void {
  screenActions.set({ ...screenActions.get(), [who]: actions });
  return () => {
    if (screenActions.get()[who] === actions) screenActions.set({ ...screenActions.get(), [who]: undefined });
  };
}
