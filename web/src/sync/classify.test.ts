import { describe, expect, it } from 'vitest';
import { backoffMs, classify } from './classify.ts';
import type { Op } from './ops.ts';

const patch: Op = { type: 'patchDocument', id: 'a', body: { seen: true, at: 1 } };
const del: Op = { type: 'deleteHighlight', id: 'h' };
const follow: Op = { type: 'putSubscription', id: 's', at: 1, body: { feed_url: 'https://x.test/f' } };

describe('classify', () => {
  it('finishes on any 2xx', () => {
    expect(classify(patch, { status: 200 }).kind).toBe('done');
    expect(classify(patch, { status: 204 }).kind).toBe('done');
  });
  it('pauses on 401 so the outbox survives a login', () => {
    expect(classify(patch, { status: 401 })).toEqual({ kind: 'pause', reason: 'signed-out' });
  });
  it('retries network errors, 5xx and 429, and says whether it looks offline', () => {
    expect(classify(patch, { status: 'network' })).toMatchObject({ kind: 'retry', offline: true });
    expect(classify(patch, { status: 503 })).toMatchObject({ kind: 'retry', offline: false });
    expect(classify(patch, { status: 429, retryAfterMs: 5000 })).toMatchObject({ kind: 'retry', afterMs: 5000 });
  });
  it('drops requests that can never succeed and says so', () => {
    for (const status of [400, 403, 404, 409, 413]) {
      const v = classify(patch, { status });
      expect(v.kind).toBe('drop');
      expect((v as { message: string }).message).toMatch(/undone/);
    }
  });
  it('counts a delete of something already gone as done', () => {
    expect(classify(del, { status: 404 }).kind).toBe('done');
  });
  it('drops a follow that failed upstream instead of retrying forever', () => {
    expect(classify(follow, { status: 502, code: 'upstream' }).kind).toBe('drop');
    expect(classify(patch, { status: 502 }).kind).toBe('retry');
  });
});

describe('backoffMs', () => {
  it('doubles from one second up to a minute', () => {
    expect([0, 1, 2, 3, 10].map((n) => backoffMs(n))).toEqual([1000, 2000, 4000, 8000, 60000]);
  });
  it('honours Retry-After when it is longer', () => {
    expect(backoffMs(0, 30_000)).toBe(30_000);
  });
});
