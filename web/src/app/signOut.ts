import { localWork } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { draftsOf } from './drafts.ts';

export async function signOutWarning(replica: Replica) {
  const { revisions, keys } = await localWork(replica.db);
  const drafts = draftsOf(replica.userId);
  return {
    replica,
    pending: revisions.length + drafts.length,
    revisions: new Map(revisions),
    recovered: new Set(keys),
    drafts: new Map(drafts.map((draft) => [draft.id, draft])),
  };
}

export type SignOutWarning = Awaited<ReturnType<typeof signOutWarning>>;

/** A send finishing is harmless. A new edit replacing it may leave the count unchanged. */
export function coversSignOut(warning: SignOutWarning, current: SignOutWarning): boolean {
  if (warning.replica !== current.replica) return false;
  for (const [seq, rev] of current.revisions) if (warning.revisions.get(seq) !== rev) return false;
  for (const key of current.recovered) if (!warning.recovered.has(key)) return false;
  for (const [id, draft] of current.drafts) {
    const old = warning.drafts.get(id);
    if (!old || old.from !== draft.from || old.to !== draft.to) return false;
  }
  return true;
}
