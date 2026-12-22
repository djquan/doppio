import type { ErrorCode } from '../api/types.ts';
import { goneIs404, labelOf, type Op } from './ops.ts';

/** What came back from sending one request. */
export type Outcome =
  | { status: 'network' }
  | { status: number; code?: ErrorCode; retryAfterMs?: number };

/** What to do about it. */
export type Verdict =
  | { kind: 'done' }
  | { kind: 'pause'; reason: 'signed-out' }
  | { kind: 'drop'; message: string | null }
  | { kind: 'retry'; afterMs?: number; offline: boolean };

export function classify(op: Op, outcome: Outcome): Verdict {
  if (outcome.status === 'network') return { kind: 'retry', offline: true };
  const { status } = outcome;
  if (status >= 200 && status < 300) return { kind: 'done' };
  if (status === 401) return { kind: 'pause', reason: 'signed-out' };
  if (status === 408 || status === 425 || status === 429) {
    return { kind: 'retry', afterMs: outcome.retryAfterMs, offline: false };
  }
  if (status === 404 && goneIs404(op)) return { kind: 'done' };
  if (status === 502 && outcome.code === 'upstream') {
    return {
      kind: 'drop',
      message:
        op.type === 'putSubscription'
          ? 'That feed could not be reached, so it was not followed.'
          : 'A site this depends on did not answer, so the change was dropped.',
    };
  }
  if (status >= 500) return { kind: 'retry', afterMs: outcome.retryAfterMs, offline: false };
  return { kind: 'drop', message: `The server refused a ${labelOf(op)}, so it was undone.` };
}

/** Milliseconds to wait after the nth failed attempt in a row, from 1 s up to a minute. */
export function backoffMs(attempt: number, retryAfterMs?: number, jitter = 0): number {
  const base = Math.min(60_000, 1000 * 2 ** Math.max(0, attempt));
  const wait = Math.max(base, retryAfterMs ?? 0);
  return Math.round(wait * (1 + 0.2 * jitter));
}
