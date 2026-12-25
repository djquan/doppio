const GAP = '\n\n';

const join = (first: string, second: string): string => first + (first && second ? GAP : '') + second;

// Another device may have appended its text before the first device retries.
function containsEdit(stored: string, edit: string): boolean {
  return stored === edit || stored.startsWith(edit + GAP) || stored.endsWith(GAP + edit) || stored.includes(GAP + edit + GAP);
}

/**
 * The note to keep when `typed`, which started from `was`, meets `stored`. Texts written apart are
 * both kept, the stored one first. `merge_note` on the server follows the same rule, so what this
 * device shows is what the server will answer.
 */
export function mergeNote(stored: string, was: string, typed: string): string {
  if (stored === was) return typed;
  if (typed === was || (typed && containsEdit(stored, typed))) return stored;
  if (was && stored.endsWith(GAP + was)) return join(stored.slice(0, -(GAP + was).length), typed);
  return join(stored, typed);
}
