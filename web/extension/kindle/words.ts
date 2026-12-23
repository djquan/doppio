import { plural } from '../../src/lib/format.ts';
import type { Outcome, Stop } from './state.ts';

/** What happened, and what the person can do about it. */
export const STOPPED: Record<Stop, string> = {
  'sign-in': 'Amazon wants you to sign in. Open your notebook. As soon as it shows your books, the sync goes on by itself.',
  check: 'Amazon wants to know that you are a person. Open your notebook and answer it there. As soon as it shows your books, the sync goes on by itself.',
  'amazon-busy': 'Amazon turned the extension away. It asks again tomorrow. If that keeps happening, disconnect Kindle.',
  'amazon-unreachable': 'Amazon did not answer. The extension tries again within the hour.',
  'page-changed': 'The notebook is not as the extension knows it, so it stopped. Nothing in Doppio was lost. The extension needs an update before it can go on.',
  'doppio-unreachable': 'Doppio did not answer. The extension tries again within the hour.',
  'doppio-old': 'Your Doppio is too old for Kindle books. Update it, then sync again.',
  token: 'Doppio does not let this token add highlights. Disconnect, and connect again with a new one.',
  'other-books': 'None of your books from before are in this notebook. Perhaps someone else is signed in to Amazon in this browser. If it is yours, press Read every book again.',
  permission: 'Chrome does not let the extension read your notebook any more. Disconnect Kindle, and connect it again.',
};

/** The ones that wait for the person. */
export const waitsForPerson = (stop: Stop | null | undefined) => stop === 'sign-in' || stop === 'check';

export function foundIn({ books, read, added, updated }: Outcome): string {
  if (!books) return 'Amazon shows no books with highlights in your notebook. If it does when you open it, the extension needs an update.';
  const news = [added && plural(added, 'new highlight'), updated && `${updated} changed`].filter(Boolean).join(' and ') || 'nothing new';
  return `${plural(books, 'book')} in your notebook, ${read === books ? 'all' : read || 'none'} read this time, ${news}.`;
}

const DAY = 24 * 60 * 60 * 1000;

/** When it was, for a sentence: "today at 14:05" or "on December 3". */
export function onDay(at: number, now = Date.now()): string {
  const time = new Date(at).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
  if (new Date(at).toDateString() === new Date(now).toDateString()) return `today at ${time}`;
  if (new Date(at).toDateString() === new Date(now - DAY).toDateString()) return `yesterday at ${time}`;
  return `on ${new Date(at).toLocaleDateString(undefined, { month: 'long', day: 'numeric' })}`;
}
