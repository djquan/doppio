import { describe, expect, it } from 'vitest';
import { makeHighlight } from '../testing/factories.ts';
import cases from './review-cases.json';
import { DAILY, reviewOf } from './review.ts';

const START = 100;

describe('the daily review', () => {
  it('brings scheduled highlights back at local midnight, before the ordinary rotation', () => {
    const at = (day: number, hour = 0) => new Date(2026, 2, day, hour).getTime();
    const mark = (id: string, day: number, review_interval_days: number) =>
      makeHighlight({ id, reviewed_at: at(day, 23), review_interval_days });
    const all = [
      makeHighlight({ id: 'regular', highlighted_at: 1 }),
      mark('tomorrow', 8, 1),
      mark('week', 2, 7),
      mark('later', 5, 7),
      mark('overdue', 1, 7),
    ];
    for (const order of [all, all.toReversed()]) {
      const review = reviewOf(order, at(9), 3);
      expect(review.list.map((h) => h.id)).toEqual(['overdue', 'week', 'tomorrow']);
      expect(review.more).toBe(1);
      expect(review.nextDue).toBe(at(12));
      expect(reviewOf(order, at(9), 100).list.map((h) => h.id)).toEqual(['overdue', 'week', 'tomorrow', 'regular']);
    }
  });

  it('counts scheduled reviews today and keeps them out of extra reviews until due', () => {
    const at = (day: number) => new Date(2026, 9, day).getTime();
    const mark = makeHighlight({ reviewed_at: at(31), review_interval_days: 30 });
    expect(reviewOf([mark], at(31))).toMatchObject({ list: [mark], done: 1, more: 0, nextDue: at(61) });
    expect(reviewOf([mark], at(60))).toMatchObject({ list: [], done: 0, more: 0, nextDue: at(61) });
    expect(reviewOf([mark], at(61))).toMatchObject({ list: [mark], done: 0, more: 0, nextDue: null });
  });

  it.each(cases)('$name', (c) => {
    const all = c.highlights.map(([id, document_id, highlighted_at, reviewed, interval]) => {
      if (typeof id !== 'string' || typeof document_id !== 'string' || typeof highlighted_at !== 'number') throw new Error(c.name);
      const reviewed_at = typeof reviewed === 'string' ? Date.parse(reviewed) : reviewed ?? null;
      const review_interval_days = typeof interval === 'number' ? interval : undefined;
      return makeHighlight({ id, document_id, highlighted_at, reviewed_at, review_interval_days });
    });
    for (const order of [all, all.toReversed()]) {
      const { list, done, more } = reviewOf(order, c.start ? Date.parse(c.start) : START, c.goal);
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
