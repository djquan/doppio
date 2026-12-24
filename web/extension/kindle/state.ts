import type { Connection } from '../connection.ts';
import type { Site } from './sites.ts';
import type { Job } from './sync.ts';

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
  /** None of the books that came before are there. Perhaps someone else is signed in to Amazon. */
  | 'other-books'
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
  /** Books that could not be read or stored, also in a sync before this one. */
  failed: { asin: string; title: string }[];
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
  /** Which one of them it is, from 1. */
  nth: number;
  /** Books to read this time. */
  due: number;
}

/** The sync that runs. */
export interface Reading {
  id: string;
  job: Job;
  progress: Progress;
  /** When the hidden page last gave a sign of life. */
  at: number;
}

const KEY = 'kindle';
const READING = 'kindle-reading';
/** One request can take a minute. A page that is silent for longer than this is gone. */
const SILENT = 3 * 60 * 1000;

export const ownerOf = ({ server, username }: Connection) => `${username} ${server}`;

export const anyKindleState = async () => ((await chrome.storage.local.get(KEY))[KEY] as KindleState | undefined) ?? null;

export async function kindleState(to: Connection): Promise<KindleState | null> {
  const state = await anyKindleState();
  return state?.owner === ownerOf(to) ? state : null;
}

export const setKindleState = (state: KindleState) => chrome.storage.local.set({ [KEY]: state });
export const clearKindleState = () => chrome.storage.local.remove(KEY);

/** Kept in memory only, so it is gone when the browser is. The laptop may have slept since `at`. */
export const anyKindleReading = async () => ((await chrome.storage.session.get(READING))[READING] as Reading | undefined) ?? null;

export async function kindleReading(): Promise<Reading | null> {
  const reading = await anyKindleReading();
  return reading && Date.now() - reading.at < SILENT ? reading : null;
}
export const setKindleReading = (reading: Reading) => chrome.storage.session.set({ [READING]: reading });
export const clearKindleReading = () => chrome.storage.session.remove(READING);
