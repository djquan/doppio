import type { ApiFailure } from '../api/client.ts';
import { goneIs404, labelOf, type Op } from './ops.ts';

/** What to do about a request that failed. */
export type Verdict =
  | { kind: 'done' }
  | { kind: 'pause'; reason: 'signed-out' }
  | { kind: 'drop'; message: string }
  /** `thisChange` means others may still get through. */
  | { kind: 'retry'; afterMs?: number; offline: boolean; thisChange?: boolean };

export function classify(op: Op, failure: ApiFailure): Verdict {
  const { status, retryAfterMs: afterMs } = failure;
  if (status === 'network') return { kind: 'retry', afterMs, offline: true };
  if (status === 401) return { kind: 'pause', reason: 'signed-out' };
  if (status === 404 && goneIs404(op)) return { kind: 'done' };
  if (failure.code === 'upstream') {
    return {
      kind: 'drop',
      message:
        op.type === 'putSubscription'
          ? 'That feed could not be reached, so it was not followed.'
          : 'A site this depends on did not answer, so the change was dropped.',
    };
  }
  // A change to one's own library is only forbidden when a proxy rewrites the request's origin,
  // so the change itself is fine and has to wait.
  if (status >= 500) return { kind: 'retry', afterMs, offline: false, thisChange: true };
  if (status === 403 || status === 408 || status === 425 || status === 429) {
    return { kind: 'retry', afterMs, offline: false };
  }
  return { kind: 'drop', message: `The server refused a ${labelOf(op)}, so it was undone.` };
}

/** Milliseconds to wait after the nth failed attempt in a row, from 1 s up to a minute. */
export function backoffMs(attempt: number, retryAfterMs?: number, jitter = 0): number {
  const base = Math.min(60_000, 1000 * 2 ** Math.max(0, attempt));
  const wait = Math.max(base, retryAfterMs ?? 0);
  return Math.round(wait * (1 + 0.2 * jitter));
}
