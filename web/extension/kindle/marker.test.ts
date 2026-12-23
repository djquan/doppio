import { describe, expect, it } from 'vitest';
import type { KindleBook } from '../../src/api/types.ts';
import { isDue, markerOf } from './marker.ts';
import type { Book } from './notebook.ts';

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const START = Date.UTC(2026, 4, 13, 9);
const book = (annotated: string | null): Book => ({ asin: 'B0', title: 't', author: null, cover: null, annotated });

/** Reads the book at each of these times, if it is due, and says when it was read. */
function readsOf(annotated: (now: number) => string | null, times: number[]): number[] {
  let known: KindleBook | undefined;
  const reads: number[] = [];
  for (const now of times) {
    const it = book(annotated(now));
    if (!isDue(it, known, now)) continue;
    reads.push(now);
    known = { asin: 'B0', document_id: 'd', marker: markerOf(it, known, now), read_at: now };
  }
  return reads;
}
const daily = (days: number) => Array.from({ length: days }, (_, i) => START + i * (DAY + 60_000));

describe('which books are read again', () => {
  it('reads until the day of the last note is over everywhere, and then leaves the book alone', () => {
    const times = daily(20);
    expect(readsOf(() => 'Wednesday May 13, 2026', times)).toEqual(times.slice(0, 4));
  });

  it('comes to rest with a day in words that it does not know', () => {
    const times = daily(20);
    expect(readsOf(() => 'zorgdag 13 blip', times)).toEqual(times.slice(0, 2));
  });

  it('does not take an unknown day for over because it was read twice within that day', () => {
    const times = [0, 1, 2, 30].map((h) => START + h * HOUR);
    expect(readsOf(() => 'zorgdag 13 blip', times)).toEqual(times);
  });

  it('reads a book with a new note', () => {
    const times = daily(10);
    const day = (now: number) => (now < times[6]! ? 'Wednesday May 13, 2026' : 'Tuesday May 19, 2026');
    expect(readsOf(day, times)).toEqual([...times.slice(0, 4), ...times.slice(6)]);
  });

  it('does not read a book again because the page changed its language', () => {
    const times = daily(10);
    expect(readsOf((now) => (now < times[5]! ? 'Wednesday May 13, 2026' : 'Mittwoch, 13. Mai 2026'), times)).toEqual(times.slice(0, 4));
  });

  it('reads every book once a month, and one without a day each time', () => {
    const times = daily(34);
    expect(readsOf(() => 'Wednesday May 13, 2026', times)).toEqual([...times.slice(0, 4), times[33]]);
    expect(readsOf(() => null, times.slice(0, 3))).toHaveLength(3);
  });
});
