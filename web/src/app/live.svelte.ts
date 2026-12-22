import type { Replica } from '../replica/replica.ts';
import { app } from './session.svelte.ts';

export interface Live<T> {
  readonly value: T;
  /** False until the first read for the current key has finished. */
  readonly ready: boolean;
}

/**
 * Read from the replica and read again whenever it changes, here or in another tab.
 * A slow older read never overwrites a newer one, and the last value stays on screen
 * while the next one loads.
 */
export function live<K, T>(key: () => K, read: (r: Replica, k: K) => Promise<T>, initial: T): Live<T> {
  let value = $state.raw(initial);
  let ready = $state(false);
  let current = 0;
  $effect(() => {
    const k = key();
    const r = app.replica;
    if (!r) return;
    value = initial;
    ready = false;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const run = async () => {
      const mine = ++current;
      const v = await read(r, k);
      if (alive && mine === current) {
        value = v;
        ready = true;
      }
    };
    void run();
    const off = r.bus.listen(() => {
      clearTimeout(timer);
      timer = setTimeout(() => void run(), 30);
    });
    return () => {
      alive = false;
      clearTimeout(timer);
      off();
    };
  });
  return {
    get value() {
      return value;
    },
    get ready() {
      return ready;
    },
  };
}
