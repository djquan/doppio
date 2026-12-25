import type { Document, Highlight, HighlightColor } from '../src/api/types.ts';

/**
 * Why Doppio did not do it. `no-page` means that this page is not one the person let the extension
 * into, and `cut-off` that the script on it belongs to an extension that was replaced.
 */
export interface Refusal {
  ok: false;
  why: 'not-connected' | 'not-a-page' | 'too-early' | 'signed-out' | 'read-only' | 'unreachable' | 'no-page' | 'cut-off' | 'gone' | 'refused';
  message: string;
}
export type Answer<T> = ({ ok: true } & T) | Refusal;

/** The popup and the settings say these. A page may not. */
export type OwnMessage =
  /** Save what is in this tab. */
  | ({ kind: 'save'; library: string } & SaveRequest)
  | { kind: 'remove'; library: string; document: string }
  | { kind: 'disconnect' };

export interface SaveRequest {
  tabId: number;
  /** What Chrome knew of the tab, for a page that cannot be read. Empty while a page is starting. */
  url: string;
  title: string;
  loading: boolean;
  /** Put this page in the place of the copy that is saved. */
  replace: boolean;
}

/**
 * `isNew` is false when it was in the library already. `whole` is false when only the link went.
 * `highlighting` says that text on the page can now be highlighted.
 */
export type Saved = Answer<{ document: Document; isNew: boolean; whole: boolean; highlighting: boolean }>;

/** What a page may know of a highlight. That is not its document, and not where Doppio is. */
export type PageHighlight = Pick<Highlight, 'id' | 'quote' | 'note' | 'color'> & {
  /** Where the words are, or null when Doppio has them without a place in its copy. */
  around: { start: number; prefix: string; suffix: string } | null;
};

/** The highlighter says these. `address` is the one the page had when the person acted. */
export type PageMessage = { address: string } & (
  | { kind: 'list' }
  | { kind: 'highlight'; id: string; quote: string; prefix: string; suffix: string; color: HighlightColor; at: number }
  | { kind: 'color'; id: string; color: HighlightColor; at: number }
  | { kind: 'note'; id: string; note: string; was: string; at: number }
  | { kind: 'delete'; id: string }
  | { kind: 'open'; id: string }
);

interface Done {
  highlight: PageHighlight;
}
/** What the answer to each of them holds. */
export interface PageAnswers {
  list: { highlights: PageHighlight[]; ink: HighlightColor };
  highlight: Done;
  color: Done;
  note: Done;
  delete: object;
  open: object;
}

/** The extension says these to a page. The answer to `shortcut` is whether the highlighter is on. */
export type Order = 'shortcut' | 'stop';

export const ask = <M extends PageMessage>(message: M): Promise<Answer<PageAnswers[M['kind']]>> => chrome.runtime.sendMessage(message);
export const tell = <T>(message: OwnMessage): Promise<T> => chrome.runtime.sendMessage(message);
