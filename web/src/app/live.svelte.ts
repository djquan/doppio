import type { Scope } from '../replica/events.ts';
import type { Replica } from '../replica/replica.ts';
import { app } from './session.svelte.ts';
import { watched } from './watched.ts';

export interface Live<T> {
  readonly value: T;
  /** False until the first read for the current key has finished. */
  readonly ready: boolean;
}

/**
 * Read from the replica, and read again whenever a store that the read looked into changes, here or
 * in another tab. A slow older read never overwrites a newer one, and the last value stays on
 * screen while the next one loads.
 */
export function live<K, T>(key: () => K, read: (r: Replica, k: K) => Promise<T>, initial: T): Live<T> {
  let value = $state.raw(initial);
  let ready = $state(false);
  let current = 0;
  let finished = 0;
  $effect(() => {
    const k = key();
    const r = app.replica;
    if (!r) return;
    value = initial;
    ready = false;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // `meta` needs no scope: a row that got another id is told of as a change to the rows.
    const from = new Set<Scope | 'meta'>();
    const db = watched(r.db, (store) => from.add(store));
    const run = async () => {
      const mine = ++current;
      const v = await read({ ...r, db }, k);
      if (alive && mine === current) {
        finished = mine;
        value = v;
        ready = true;
      }
    };
    void run();
    const off = r.bus.listen((changed) => {
      // A read that is still going may have more stores to look into.
      if (current === finished && !changed.some((scope) => from.has(scope))) return;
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
