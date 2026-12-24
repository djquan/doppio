import type { ApiFailure } from '../api/client.ts';
import { goneIs404, labelOf, type Op } from './ops.ts';

/**
 * The refusals that can never turn into a success. An app that has not updated yet may meet one it
 * does not know, and then keeps the change for the version that does.
 */
const FINAL: ReadonlySet<string> = new Set(['invalid', 'not_found', 'conflict', 'too_large']);

export const isNotFound = (failure: ApiFailure): boolean => failure.status === 404 && failure.code === 'not_found';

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
  if (isNotFound(failure) && goneIs404(op)) return { kind: 'done' };
  if (failure.code === 'upstream' && op.type === 'putSubscription') {
    return { kind: 'drop', message: 'That feed could not be reached, so it was not followed.' };
  }
  if (status < 500 && FINAL.has(failure.code)) {
    return { kind: 'drop', message: `The server refused a ${labelOf(op)}, so it was undone.` };
  }
  // A change to one's own library is only forbidden when a proxy rewrites the request's origin,
  // so the change itself is fine and has to wait. So does everything else when the server is busy.
  const everything = status === 403 || status === 408 || status === 425 || status === 429;
  return { kind: 'retry', afterMs, offline: false, ...(everything ? {} : { thisChange: true }) };
}

/** A longer timer fires at once. */
const LONGEST_TIMER = 2 ** 31 - 1;

/** Milliseconds to wait after the nth failed attempt in a row, from 1 s up to a minute. */
export function backoffMs(attempt: number, retryAfterMs?: number, jitter = 0): number {
  const base = Math.min(60_000, 1000 * 2 ** Math.max(0, attempt));
  const wait = Math.max(base, retryAfterMs ?? 0);
  return Math.min(LONGEST_TIMER, Math.round(wait * (1 + 0.2 * jitter)));
}
