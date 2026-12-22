import { createBus, type Bus } from './events.ts';
import { openReplica, type Db, type Trouble } from './db.ts';

/** One signed-in person's local copy, and the way to hear when it changes. */
export interface Replica {
  userId: string;
  db: Db;
  bus: Bus;
}

export async function openUserReplica(userId: string, onTrouble?: (t: Trouble) => void): Promise<Replica> {
  return { userId, db: await openReplica(userId, onTrouble), bus: createBus(userId) };
}

export function closeReplica(r: Replica): void {
  r.bus.close();
  r.db.close();
}
