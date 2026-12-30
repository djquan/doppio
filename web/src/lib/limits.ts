/** What the server refuses. The numbers are in crates/doppio-server/src/api and auth. */
export const MAX = { note: 20_000, quote: 20_000, tag: 64, tags: 50, saveTitle: 500, feedName: 200, folder: 200 } as const;
export const OPML_BYTES = 5 * 1024 * 1024;
export const PASSWORD_MIN = 10;
export const PASSWORD_MAX = 256;
export const LOCKOUT_MINUTES = 15;

/** The server counts code points. `length` counts an emoji as two. */
export function countChars(text: string): number {
  let n = 0;
  for (const _ of text) n++;
  return n;
}

export function newPasswordProblem(text: string): string {
  const count = countChars(text);
  return count < PASSWORD_MIN || count > PASSWORD_MAX
    ? `Use ${PASSWORD_MIN} to ${PASSWORD_MAX} characters for the new password.` : '';
}

export const clip = (text: string, max: number): string => (text.length <= max ? text : [...text].slice(0, max).join(''));

const NAMES = { note: 'A note', quote: 'A highlight', tag: 'A tag', saveTitle: 'A title', feedName: 'A feed name', folder: 'A folder name' } as const;

/** What to tell the person, or an empty string if the server will take it. */
export function tooLong(what: keyof typeof NAMES, text: string): string {
  if (text.length <= MAX[what]) return '';
  const count = countChars(text);
  if (count <= MAX[what]) return '';
  return `${NAMES[what]} can have at most ${MAX[what].toLocaleString('en')} characters. This one has ${count.toLocaleString('en')}.`;
}

export function badTags(tags: readonly string[]): string {
  const long = tags.map((t) => tooLong('tag', t)).find(Boolean);
  if (long) return long;
  return tags.length > MAX.tags ? `There can be at most ${MAX.tags} tags.` : '';
}

/** The address to save, or why it cannot be saved. */
export function pageAddress(text: string): { href: string } | { problem: string } {
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    return { problem: 'Enter a full web address, starting with http:// or https://.' };
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') return { problem: 'Enter a full web address, starting with http:// or https://.' };
  if (url.username || url.password) return { problem: 'Doppio cannot save an address that has a user name or password in it. Take it out and try again.' };
  return { href: url.href };
}
