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
export function live<K, T>(key: () => K, read: (r: Replica, k: K, current: () => boolean) => Promise<T>, initial: T): Live<T> {
  let value = $state.raw(initial);
  let ready = $state(false);
  $effect(() => {
    const k = key();
    const r = app.replica;
    if (!r) return;
    value = initial;
    ready = false;
    let alive = true;
    let version = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // `meta` needs no scope: a row that got another id is told of as a change to the rows.
    const from = new Set<Scope | 'meta'>();
    const db = watched(r.db, (store) => {
      if (store === 'lookup') from.add('documents');
      else if (store === 'contentInfo') from.add('content');
      else from.add(store);
    });
    const run = async () => {
      const mine = version;
      const needed = () => alive && mine === version && r.open;
      const v = await read({ ...r, db }, k, needed);
      if (needed()) {
        value = v;
        ready = true;
      }
    };
    void run();
    const off = r.bus.listen((changed) => {
      // The proxy records each store before reading it. Discard stale work even during the debounce.
      if (!changed.some((scope) => from.has(scope))) return;
      version++;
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
