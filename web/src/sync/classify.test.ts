import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '../api/client.ts';
import type { ErrorCode } from '../api/types.ts';
import { backoffMs, classify } from './classify.ts';
import type { Op } from './ops.ts';

const patch: Op = { type: 'patchDocument', id: 'a', body: { seen: true, at: 1 } };
const del: Op = { type: 'deleteHighlight', id: 'h' };
const follow: Op = { type: 'putSubscription', id: 's', at: 1, body: { feed_url: 'https://x.test/f' } };

const refused = (status: number, code: ErrorCode, retryAfterMs?: number): ApiFailure => ({ status, code, message: code, retryAfterMs });

describe('classify', () => {
  it('pauses on 401 so the outbox survives a login', () => {
    expect(classify(patch, refused(401, 'unauthorized'))).toEqual({ kind: 'pause', reason: 'signed-out' });
  });
  it('retries when nobody answered, on 5xx and on 429, and says whether it looks offline', () => {
    expect(classify(patch, { status: 'network', message: '' })).toMatchObject({ kind: 'retry', offline: true });
    expect(classify(patch, refused(500, 'internal'))).toMatchObject({ kind: 'retry', offline: false });
    expect(classify(patch, refused(429, 'rate_limited', 5000))).toMatchObject({ kind: 'retry', afterMs: 5000 });
  });
  it('drops requests that can never succeed and says so', () => {
    for (const failure of [refused(400, 'invalid'), refused(404, 'not_found'), refused(409, 'conflict'), refused(413, 'too_large')]) {
      expect(classify(patch, failure)).toEqual({ kind: 'drop', message: expect.stringMatching(/undone/) });
    }
  });
  it('keeps a change that is only refused because of where it seems to come from', () => {
    expect(classify(patch, refused(403, 'forbidden')).kind).toBe('retry');
  });
  it('keeps a change that is refused for a reason only a later version knows', () => {
    const unheard = refused(422, 'needs_newer_app' as ErrorCode);
    expect(classify(patch, unheard)).toEqual({ kind: 'retry', offline: false, thisChange: true, afterMs: undefined });
  });
  it('counts a delete of something already gone as done', () => {
    expect(classify(del, refused(404, 'not_found')).kind).toBe('done');
  });
  it('does not bother a person with the place in an article that is gone', () => {
    const place: Op = { type: 'patchDocument', id: 'a', body: { progress: 0.4, at: 1 } };
    expect(classify(place, refused(404, 'not_found')).kind).toBe('done');
    expect(classify(place, refused(400, 'invalid')).kind).toBe('drop');
  });
  it('does not bother a person with the review of a highlight that is gone, only with an edit of it', () => {
    const review: Op = { type: 'patchHighlight', id: 'h', body: { reviewed_at: 1, at: 1 } };
    expect(classify(review, refused(404, 'not_found')).kind).toBe('done');
    const edit: Op = { type: 'patchHighlight', id: 'h', body: { reviewed_at: 1, color: 'blue', at: 1 } };
    expect(classify(edit, refused(404, 'not_found')).kind).toBe('drop');
  });
  it('drops a follow that failed upstream instead of retrying forever', () => {
    expect(classify(follow, refused(502, 'upstream')).kind).toBe('drop');
  });
});

describe('backoffMs', () => {
  it('doubles from one second up to a minute', () => {
    expect([0, 1, 2, 3, 10].map((n) => backoffMs(n))).toEqual([1000, 2000, 4000, 8000, 60000]);
  });
  it('honours Retry-After when it is longer', () => {
    expect(backoffMs(0, 30_000)).toBe(30_000);
  });
  it('stays within what a timer can wait', () => {
    expect(backoffMs(0, 30 * 24 * 3_600_000, 1)).toBe(2 ** 31 - 1);
  });
});
