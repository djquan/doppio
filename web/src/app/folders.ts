import { store } from '../lib/store.ts';

/** The feed folders this person closed, on this device. */
export const closedFolders = store<string[]>([]);
const keyOf = (userId: string) => `doppio.closedFolders.${userId}`;

export function loadFolders(userId: string): void {
  let names: unknown = null;
  try {
    names = JSON.parse(localStorage.getItem(keyOf(userId)) ?? '[]');
  } catch {
    // A value nobody can read is the same as none.
  }
  closedFolders.set(Array.isArray(names) ? names.filter((n) => typeof n === 'string') : []);
}

export function toggleFolder(userId: string, name: string): void {
  closedFolders.update((names) => (names.includes(name) ? names.filter((n) => n !== name) : [...names, name]));
  localStorage.setItem(keyOf(userId), JSON.stringify(closedFolders.get()));
}

export const dropFolders = (userId: string): void => localStorage.removeItem(keyOf(userId));
