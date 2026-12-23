import type { Subscription } from '../api/types.ts';

export interface FeedFolder {
  /** Null for the feeds without a folder, which come last. */
  name: string | null;
  feeds: Subscription[];
}

export function byFolder(subs: Subscription[]): FeedFolder[] {
  const folders = new Map<string | null, Subscription[]>();
  for (const s of [...subs].sort((a, b) => a.title.localeCompare(b.title))) {
    const name = s.folder || null;
    folders.set(name, [...(folders.get(name) ?? []), s]);
  }
  return [...folders]
    .map(([name, feeds]) => ({ name, feeds }))
    .sort((a, b) => (a.name === null ? 1 : b.name === null ? -1 : a.name.localeCompare(b.name)));
}

export const foldersOf = (subs: Subscription[]): string[] => byFolder(subs).flatMap((f) => f.name ?? []);
