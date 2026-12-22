import { createBus, type Bus } from './events.ts';
import { openReplica, type Db } from './db.ts';

/** One signed-in person's local copy, and the way to hear when it changes. */
export interface Replica {
  userId: string;
  db: Db;
  bus: Bus;
}

export async function openUserReplica(userId: string): Promise<Replica> {
  return { userId, db: await openReplica(userId), bus: createBus(userId) };
}

export function closeReplica(r: Replica): void {
  r.bus.close();
  r.db.close();
}
