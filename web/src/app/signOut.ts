import { localWork, type LocalWork } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import { draftKey, draftsOf } from './drafts.ts';
import { same } from '../lib/same.ts';

export async function signOutWarning(replica: Replica) {
  return warningFor(replica, await localWork(replica.db));
}

export function warningFor(replica: Replica, { version, revisions, keys }: LocalWork) {
  const drafts = draftsOf(replica.userId);
  return {
    replica,
    version,
    pending: revisions.length + drafts.length,
    revisions: new Map(revisions),
    recovered: new Set(keys),
    drafts: new Map(drafts.map((draft) => [draftKey(draft), draft])),
  };
}

export type SignOutWarning = Awaited<ReturnType<typeof signOutWarning>>;

/** A send finishing is harmless. A new edit replacing it may leave the count unchanged. */
export function coversSignOut(warning: SignOutWarning, current: SignOutWarning): boolean {
  if (warning.replica !== current.replica || warning.version !== current.version) return false;
  for (const [seq, rev] of current.revisions) if (warning.revisions.get(seq) !== rev) return false;
  for (const key of current.recovered) if (!warning.recovered.has(key)) return false;
  for (const [id, draft] of current.drafts) {
    const old = warning.drafts.get(id);
    if (!same(old, draft)) return false;
  }
  return true;
}
