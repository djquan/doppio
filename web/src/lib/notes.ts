const GAP = '\n\n';

const join = (first: string, second: string): string => first + (first && second ? GAP : '') + second;

/**
 * The note to keep when `typed`, which started from `was`, meets `stored`. Texts written apart are
 * both kept, the stored one first. `merge_note` on the server follows the same rule, so what this
 * device shows is what the server will answer.
 */
export function mergeNote(stored: string, was: string, typed: string): string {
  if (stored === was) return typed;
  if (typed && (stored === typed || stored.endsWith(GAP + typed))) return stored;
  if (was && stored.endsWith(GAP + was)) return join(stored.slice(0, -(GAP + was).length), typed);
  return join(stored, typed);
}
