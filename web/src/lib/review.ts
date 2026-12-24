import type { Highlight } from '../api/types.ts';

/** How many highlights make one day's review. */
export const DAILY = 5;

export interface Review {
  /** First what was looked at today, in that order, and then what comes next. */
  list: Highlight[];
  /** How many of them were looked at. */
  done: number;
  /** How many more there are that a person did not look at today. */
  more: number;
}

const seenAt = (h: Highlight) => h.reviewed_at ?? h.highlighted_at;
const byAge = (a: Highlight, b: Highlight) => seenAt(a) - seenAt(b) || (a.id < b.id ? -1 : 1);

/**
 * The review of the day that began at `start`, with `goal` highlights in it, or all that were
 * looked at if those are more. What was not seen for the longest comes first. Only highlights that
 * never came up before take turns by article, because one that did would otherwise come back while
 * others of a long article still wait.
 *
 * Each choice depends only on what was looked at today and on what is left, so a review that began
 * on one device goes on on another. `reviewOf` in the Android app follows the same rule, and
 * review-cases.json holds both to it.
 */
export function reviewOf(all: readonly Highlight[], start: number, goal: number = DAILY): Review {
  const today = (h: Highlight) => (h.reviewed_at ?? 0) >= start;
  const list = all.filter(today).sort(byAge);
  const rest = all.filter((h) => !today(h)).sort(byAge);
  const done = list.length;
  const taken = new Map<string, number>();
  const turnOf = (h: Highlight) => taken.get(h.document_id) ?? 0;
  const take = (h: Highlight) => taken.set(h.document_id, turnOf(h) + 1);
  list.forEach(take);
  while (list.length < goal && rest.length) {
    let next = rest[0]!;
    if (next.reviewed_at === null) {
      for (const h of rest) if (h.reviewed_at === null && turnOf(h) < turnOf(next)) next = h;
    }
    rest.splice(rest.indexOf(next), 1);
    take(next);
    list.push(next);
  }
  return { list, done, more: rest.length };
}
