import type { Highlight } from '../api/types.ts';

/** How many highlights make one day's review. */
export const DAILY = 5;

export interface Review {
  /** First what was looked at today, in that order, and then what comes next. */
  list: Highlight[];
  /** How many of them were looked at. */
  done: number;
  /** Eligible for extra review today. */
  more: number;
  /** The first scheduled review after today, at local midnight. */
  nextDue: number | null;
}

const seenAt = (h: Highlight) => h.reviewed_at ?? h.highlighted_at;
const byAge = (a: Highlight, b: Highlight) => seenAt(a) - seenAt(b) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

export function scheduledFor(h: Highlight): number | null {
  if (h.reviewed_at == null || !h.review_interval_days) return null;
  const day = new Date(h.reviewed_at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + h.review_interval_days).getTime();
}

export const reviewDate = (at: number) => new Date(at).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

/**
 * The review of the day that began at `start`, with `goal` highlights in it, or all that were
 * looked at if those are more. Scheduled highlights come first once due, then the oldest. Only highlights that
 * never came up before take turns by article, because one that did would otherwise come back while
 * others of a long article still wait.
 *
 * Each choice depends only on what was looked at today and on what is left, so a review that began
 * on one device goes on on another. `reviewOf` in the Android app follows the same rule, and
 * review-cases.json holds both to it.
 */
export function reviewOf(all: readonly Highlight[], start: number, goal: number = DAILY): Review {
  const list: Highlight[] = [];
  const due: { mark: Highlight; at: number }[] = [];
  const rest: Highlight[] = [];
  let nextDue: number | null = null;
  for (const mark of all) {
    const at = scheduledFor(mark);
    if (at !== null && at > start) nextDue = Math.min(nextDue ?? at, at);
    if (mark.reviewed_at != null && mark.reviewed_at >= start) list.push(mark);
    else if (at === null) rest.push(mark);
    else if (at <= start) due.push({ mark, at });
  }
  list.sort(byAge);
  const done = list.length;
  due.sort((a, b) => a.at - b.at || byAge(a.mark, b.mark));
  for (const { mark } of due) {
    if (list.length >= goal) break;
    list.push(mark);
  }
  const more = rest.length + due.length - (list.length - done);
  if (list.length >= goal) return { list, done, more, nextDue };
  rest.sort(byAge);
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
  return { list, done, more: rest.length, nextDue };
}
