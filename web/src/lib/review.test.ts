import { describe, expect, it } from 'vitest';
import { makeHighlight } from '../testing/factories.ts';
import cases from './review-cases.json';
import { DAILY, reviewOf } from './review.ts';

const START = 100;

describe('the daily review', () => {
  it.each(cases)('$name', (c) => {
    const all = c.highlights.map(([id, document_id, highlighted_at, reviewed_at]) => makeHighlight({ id, document_id, highlighted_at, reviewed_at } as object));
    for (const order of [all, all.toReversed()]) {
      const { list, done, more } = reviewOf(order, START, c.goal);
      expect({ list: list.map((h) => h.id), done, more }).toEqual({ list: c.list, done: c.done, more: c.more });
    }
  });

  it('stays the same five all day, in whatever order they are looked at', () => {
    const all = Array.from({ length: 24 }, (_, i) => makeHighlight({ id: `h${i}`, document_id: `d${(i * i) % 7}`, highlighted_at: (i * 37) % 90 }));
    const planned = reviewOf(all, START).list.map((h) => h.id);
    expect(planned).toHaveLength(DAILY);
    const looked = new Map<string, number>();
    for (const [n, i] of [3, 0, 4, 1, 2].entries()) {
      looked.set(planned[i]!, START + n);
      const now = reviewOf(all.map((h) => ({ ...h, reviewed_at: looked.get(h.id) ?? null })), START);
      expect(now.list.map((h) => h.id).sort()).toEqual([...planned].sort());
      expect(now.done).toBe(n + 1);
    }
  });

  it('shows every highlight before any comes back, also when most are of one article', () => {
    let all = Array.from({ length: 23 }, (_, i) => makeHighlight({ id: `h${i}`, document_id: `d${Math.max(0, i - 19)}`, highlighted_at: i }));
    const seen = new Set<string>();
    for (let day = 1; seen.size < all.length; day++) {
      const ids = reviewOf(all, day * START).list.map((h) => h.id);
      const fresh = ids.filter((id) => !seen.has(id));
      expect(fresh).toHaveLength(Math.min(DAILY, all.length - seen.size));
      for (const id of fresh) seen.add(id);
      all = all.map((h) => (ids.includes(h.id) ? { ...h, reviewed_at: day * START + ids.indexOf(h.id) } : h));
    }
  });
});
