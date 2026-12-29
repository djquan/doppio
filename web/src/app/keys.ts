/** Every keyboard shortcut, in one table. The help screen renders from it. */

export type Scope = 'everywhere' | 'list' | 'reader' | 'review';

/** What the current screen offers to the keyboard. */
export interface KeyActions {
  go(href: string): void;
  help(): void;
  focusSearch(): void;
  undo(): void;
  list?: {
    move(delta: 1 | -1): void;
    open(): void;
    move_to(place: 'archive' | 'later' | 'inbox'): void;
    toggleSeen(): void;
    allSeen(): void;
    remove(): void;
  };
  reader?: {
    back(): void;
    article(delta: 1 | -1): void;
    page(): void;
    move_to(place: 'archive' | 'later' | 'inbox'): void;
    toggleSeen(): void;
    remove(): void;
    highlight(): void;
    note(): void;
    block(delta: 1 | -1): void;
    list(): void;
    contents(): void;
    find(): void;
    pages(): void;
    size(delta: 1 | -1): void;
    width(delta: 1 | -1): void;
  };
  review?: {
    next(): void;
    back(): void;
    open(): void;
    edit(): void;
  };
}

export interface Binding {
  /** One key, or two separated by a space for a sequence. */
  keys: string;
  /** Another key that does the same. */
  also?: string;
  scope: Scope;
  label: string;
  /** Goes on for as long as the key is held down. */
  held?: true;
  run(a: KeyActions): void;
}

const goTo = (label: string, key: string, href: string): Binding => ({
  keys: `g ${key}`,
  scope: 'everywhere',
  label,
  run: (a) => a.go(href),
});

export const BINDINGS: Binding[] = [
  { keys: 'j', also: 'ArrowDown', scope: 'list', label: 'Next item', held: true, run: (a) => a.list?.move(1) },
  { keys: 'k', also: 'ArrowUp', scope: 'list', label: 'Previous item', held: true, run: (a) => a.list?.move(-1) },
  { keys: 'Enter', scope: 'list', label: 'Open the item', run: (a) => a.list?.open() },
  { keys: 'e', scope: 'list', label: 'Archive', run: (a) => a.list?.move_to('archive') },
  { keys: 'l', scope: 'list', label: 'Read later', run: (a) => a.list?.move_to('later') },
  { keys: 'i', scope: 'list', label: 'Move to inbox', run: (a) => a.list?.move_to('inbox') },
  { keys: 'm', scope: 'list', label: 'Mark as seen or unseen', run: (a) => a.list?.toggleSeen() },
  { keys: 'M', scope: 'list', label: 'Mark everything in the list as seen', run: (a) => a.list?.allSeen() },
  { keys: '#', also: 'Delete', scope: 'list', label: 'Delete, after asking', run: (a) => a.list?.remove() },

  { keys: 'j', scope: 'reader', label: 'Next article', run: (a) => a.reader?.article(1) },
  { keys: 'k', scope: 'reader', label: 'Previous article', run: (a) => a.reader?.article(-1) },
  { keys: 'Space', scope: 'reader', label: 'Read on, and open the next article at the end', run: (a) => a.reader?.page() },
  { keys: 'ArrowDown', scope: 'reader', label: 'Next paragraph', held: true, run: (a) => a.reader?.block(1) },
  { keys: 'ArrowUp', scope: 'reader', label: 'Previous paragraph', held: true, run: (a) => a.reader?.block(-1) },
  { keys: 'h', scope: 'reader', label: 'Highlight the selection or the paragraph', run: (a) => a.reader?.highlight() },
  { keys: 'n', scope: 'reader', label: 'Highlight with a note', run: (a) => a.reader?.note() },
  { keys: 'u', scope: 'reader', label: 'Back to the list', run: (a) => a.reader?.back() },
  { keys: 'e', scope: 'reader', label: 'Archive', run: (a) => a.reader?.move_to('archive') },
  { keys: 'l', scope: 'reader', label: 'Read later', run: (a) => a.reader?.move_to('later') },
  { keys: 'i', scope: 'reader', label: 'Move to inbox', run: (a) => a.reader?.move_to('inbox') },
  { keys: 'm', scope: 'reader', label: 'Mark as seen or unseen', run: (a) => a.reader?.toggleSeen() },
  { keys: '#', also: 'Delete', scope: 'reader', label: 'Delete, after asking', run: (a) => a.reader?.remove() },

  { keys: '[', scope: 'reader', label: 'Show or hide the list beside the article', run: (a) => a.reader?.list() },
  { keys: 'c', scope: 'reader', label: 'Contents', run: (a) => a.reader?.contents() },
  { keys: 'f', scope: 'reader', label: 'Find in article', run: (a) => a.reader?.find() },
  { keys: 'o', scope: 'reader', label: 'Original pages of a PDF, or its text', run: (a) => a.reader?.pages() },
  { keys: '+', also: '=', scope: 'reader', label: 'Larger text', run: (a) => a.reader?.size(1) },
  { keys: '-', scope: 'reader', label: 'Smaller text', run: (a) => a.reader?.size(-1) },
  { keys: '>', scope: 'reader', label: 'Longer lines', run: (a) => a.reader?.width(1) },
  { keys: '<', scope: 'reader', label: 'Shorter lines', run: (a) => a.reader?.width(-1) },

  { keys: 'j', also: 'Space', scope: 'review', label: 'Next highlight', run: (a) => a.review?.next() },
  { keys: 'k', scope: 'review', label: 'Previous highlight', run: (a) => a.review?.back() },
  { keys: 'o', also: 'Enter', scope: 'review', label: 'Open the article', run: (a) => a.review?.open() },
  { keys: 'n', scope: 'review', label: 'Write a note', run: (a) => a.review?.edit() },

  { keys: 'z', scope: 'everywhere', label: 'Undo, again and again', run: (a) => a.undo() },
  { keys: '/', scope: 'everywhere', label: 'Search', run: (a) => a.focusSearch() },
  { keys: '?', scope: 'everywhere', label: 'Show these shortcuts', run: (a) => a.help() },
  goTo('Go to the inbox', 'i', '#/inbox'),
  goTo('Go to read later', 'l', '#/later'),
  goTo('Go to the archive', 'a', '#/archive'),
  goTo('Go to feeds', 'f', '#/feed'),
  goTo('Go to highlights', 'h', '#/highlights'),
  goTo('Go to the daily review', 'r', '#/review'),
  goTo('Go to settings', 's', '#/settings/feeds'),
  { keys: 'A', scope: 'everywhere', label: 'Add and manage feeds', run: (a) => a.go('#/settings/feeds') },
];

export const SCOPE_TITLES: Record<Scope, string> = {
  list: 'In a list',
  reader: 'While reading',
  review: 'In the daily review',
  everywhere: 'Anywhere',
};

export function keyLabel(keys: string): string[] {
  const names: Record<string, string> = { ArrowDown: '↓', ArrowUp: '↑' };
  return keys.split(' ').map((k) => names[k] ?? (/^[A-Z]$/.test(k) ? `Shift+${k}` : k));
}

/** What a person types in. A choice, a tick and a file are inputs too, but take no text. */
export const TYPED = 'input:not([type="radio"], [type="checkbox"], [type="file"]), textarea';
const FIELDS = `${TYPED}, select, [contenteditable]:not([contenteditable="false"])`;
const PRESSABLE = 'a[href], button, summary, input, [role="button"]';

/** Does the focused element do something of its own with this key? Then no shortcut may take it. */
export function ownsKey(target: EventTarget | null, key: string): boolean {
  if (!(target instanceof Element)) return false;
  const own = key === 'Enter' || key === ' ' ? PRESSABLE : key.startsWith('Arrow') ? '[type="radio"]' : null;
  return !!target.closest(FIELDS) || (!!own && !!target.closest(own));
}

/** The key as the table names it. Caps Lock does not make a letter another key, only Shift does. */
export const keyOf = (e: Pick<KeyboardEvent, 'key' | 'shiftKey'>): string =>
  e.key === ' ' ? (e.shiftKey ? 'Shift+Space' : 'Space') : /^[a-z]$/i.test(e.key) ? (e.shiftKey ? e.key.toUpperCase() : e.key.toLowerCase()) : e.key;

export interface Matcher {
  /** Returns the binding to run, 'wait' after a prefix key, or null. */
  press(key: string, scopes: Scope[]): Binding | 'wait' | null;
  reset(): void;
}

export function createMatcher(bindings: Binding[] = BINDINGS, now: () => number = Date.now, windowMs = 1200): Matcher {
  let prefix: string | null = null;
  let at = 0;
  const prefixes = new Set(bindings.filter((b) => b.keys.includes(' ')).map((b) => b.keys.split(' ')[0]!));
  return {
    reset() {
      prefix = null;
    },
    press(key, scopes) {
      const live = prefix && now() - at <= windowMs ? prefix : null;
      prefix = null;
      if (live) {
        const hit = bindings.find((b) => b.keys === `${live} ${key}` && scopes.includes(b.scope));
        if (hit) return hit;
      }
      const single = [...scopes]
        .sort((x, y) => (x === 'everywhere' ? 1 : 0) - (y === 'everywhere' ? 1 : 0))
        .flatMap((s) => bindings.filter((b) => b.scope === s && (b.keys === key || b.also === key)))[0];
      if (single) return single;
      if (prefixes.has(key)) {
        prefix = key;
        at = now();
        return 'wait';
      }
      return null;
    },
  };
}
