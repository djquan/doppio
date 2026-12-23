import { createBus, type Bus } from './events.ts';
import { openReplica, type Db, type Trouble } from './db.ts';

/** One signed-in person's local copy, and the way to hear when it changes. */
export interface Replica {
  userId: string;
  db: Db;
  bus: Bus;
  /** False once the person signed out, here or in another tab. Nothing of theirs may be stored any more. */
  open: boolean;
}

export async function openUserReplica(userId: string, onTrouble?: (t: Trouble) => void): Promise<Replica> {
  const db = await openReplica(userId, onTrouble);
  const r: Replica = { userId, db, bus: createBus(userId), open: true };
  // Another tab deletes the copy, or has a newer version of it.
  db.addEventListener('versionchange', () => (r.open = false));
  return r;
}

export function closeReplica(r: Replica): void {
  r.open = false;
  r.bus.close();
  r.db.close();
}
