import type { Connection } from '../connection.ts';
import type { Site } from './sites.ts';

/** Why a sync ended before it was done. */
export type Stop =
  /** Amazon asks for a sign-in. */
  | 'sign-in'
  /** Amazon asks whether this is a person. */
  | 'check'
  | 'amazon-busy'
  | 'amazon-unreachable'
  | 'page-changed'
  | 'doppio-unreachable'
  /** It has no place for Kindle books yet. */
  | 'doppio-old'
  | 'token'
  /** Chrome does not let the extension reach Amazon any more. */
  | 'permission';

export interface Counts {
  /** Books in the notebook, and those of them that were read this time. */
  books: number;
  read: number;
  added: number;
  updated: number;
  /** Highlights in the books that were read, of which Amazon shows no text. */
  hidden: number;
  /** Titles of books that could not be read or stored. */
  failed: string[];
}

export interface Outcome extends Counts {
  at: number;
  stop: Stop | null;
  /** What exactly was not as expected, for whoever repairs it. */
  detail?: string;
}

export interface KindleState {
  site: Site;
  /** Whose library the highlights go to. Another person on this browser has to connect Kindle anew. */
  owner: string;
  connectedAt: number;
  nextAt: number;
  last: Outcome | null;
  /** When a sync last came to its end. */
  syncedAt: number | null;
}

export interface Progress extends Counts {
  /** The book that is being read, or empty before the first. */
  title: string;
  /** Books to read this time. */
  due: number;
}

const KEY = 'kindle';
const PROGRESS = 'kindle-progress';

export const ownerOf = ({ server, username }: Connection) => `${username} ${server}`;

export async function kindleState(to: Connection): Promise<KindleState | null> {
  const state = (await chrome.storage.local.get(KEY))[KEY] as KindleState | undefined;
  return state?.owner === ownerOf(to) ? state : null;
}

export const setKindleState = (state: KindleState) => chrome.storage.local.set({ [KEY]: state });
export const clearKindleState = () => chrome.storage.local.remove(KEY);

/** Gone when the browser is, as is the sync it tells about. */
export const kindleProgress = async () => ((await chrome.storage.session.get(PROGRESS))[PROGRESS] as Progress | undefined) ?? null;
export const setKindleProgress = (progress: Progress) => chrome.storage.session.set({ [PROGRESS]: progress });
export const clearKindleProgress = () => chrome.storage.session.remove(PROGRESS);
