/** Every keyboard shortcut, in one table. The help screen renders from it. */

export type Scope = 'everywhere' | 'list' | 'reader';

/** What the current screen offers to the keyboard. */
export interface KeyActions {
  go(href: string): void;
  help(): void;
  focusSearch(): void;
  list?: {
    move(delta: 1 | -1): void;
    open(): void;
    move_to(place: 'archive' | 'later' | 'inbox'): void;
    toggleSeen(): void;
  };
  reader?: {
    back(): void;
    move_to(place: 'archive' | 'later' | 'inbox'): void;
    toggleSeen(): void;
    highlight(): void;
    note(): void;
    block(delta: 1 | -1): void;
  };
}

export interface Binding {
  /** One key, or two separated by a space for a sequence. */
  keys: string;
  scope: Scope;
  label: string;
  run(a: KeyActions): void;
}

const goTo = (label: string, key: string, href: string): Binding => ({
  keys: `g ${key}`,
  scope: 'everywhere',
  label,
  run: (a) => a.go(href),
});

export const BINDINGS: Binding[] = [
  { keys: 'j', scope: 'list', label: 'Next item', run: (a) => a.list?.move(1) },
  { keys: 'k', scope: 'list', label: 'Previous item', run: (a) => a.list?.move(-1) },
  { keys: 'Enter', scope: 'list', label: 'Open the item', run: (a) => a.list?.open() },
  { keys: 'e', scope: 'list', label: 'Archive', run: (a) => a.list?.move_to('archive') },
  { keys: 'l', scope: 'list', label: 'Read later', run: (a) => a.list?.move_to('later') },
  { keys: 'i', scope: 'list', label: 'Move to inbox', run: (a) => a.list?.move_to('inbox') },
  { keys: 'm', scope: 'list', label: 'Mark read or unread', run: (a) => a.list?.toggleSeen() },

  { keys: 'j', scope: 'reader', label: 'Next paragraph', run: (a) => a.reader?.block(1) },
  { keys: 'k', scope: 'reader', label: 'Previous paragraph', run: (a) => a.reader?.block(-1) },
  { keys: 'h', scope: 'reader', label: 'Highlight the selection or the paragraph', run: (a) => a.reader?.highlight() },
  { keys: 'n', scope: 'reader', label: 'Highlight with a note', run: (a) => a.reader?.note() },
  { keys: 'u', scope: 'reader', label: 'Back to the list', run: (a) => a.reader?.back() },
  { keys: 'e', scope: 'reader', label: 'Archive', run: (a) => a.reader?.move_to('archive') },
  { keys: 'l', scope: 'reader', label: 'Read later', run: (a) => a.reader?.move_to('later') },
  { keys: 'i', scope: 'reader', label: 'Move to inbox', run: (a) => a.reader?.move_to('inbox') },
  { keys: 'm', scope: 'reader', label: 'Mark read or unread', run: (a) => a.reader?.toggleSeen() },

  { keys: '/', scope: 'everywhere', label: 'Search', run: (a) => a.focusSearch() },
  { keys: '?', scope: 'everywhere', label: 'Show these shortcuts', run: (a) => a.help() },
  goTo('Go to the inbox', 'i', '#/inbox'),
  goTo('Go to read later', 'l', '#/later'),
  goTo('Go to the archive', 'a', '#/archive'),
  goTo('Go to feeds', 'f', '#/feed'),
  goTo('Go to highlights', 'h', '#/highlights'),
  goTo('Go to settings', 's', '#/settings/feeds'),
];

export const SCOPE_TITLES: Record<Scope, string> = {
  list: 'In a list',
  reader: 'While reading',
  everywhere: 'Anywhere',
};

export function keyLabel(keys: string): string[] {
  return keys.split(' ');
}

const FIELDS = 'input, textarea, select, [contenteditable]:not([contenteditable="false"])';
const PRESSABLE = 'a[href], button, summary, [role="button"]';

/** Does the focused element do something of its own with this key? Then no shortcut may take it. */
export function ownsKey(target: EventTarget | null, key: string): boolean {
  if (!(target instanceof Element)) return false;
  return !!target.closest(FIELDS) || ((key === 'Enter' || key === ' ') && !!target.closest(PRESSABLE));
}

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
        .flatMap((s) => bindings.filter((b) => b.scope === s && b.keys === key))[0];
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
