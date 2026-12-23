import { openUserReplica, closeReplica, type Replica } from '../../replica/replica.ts';
import { deleteReplica } from '../../replica/db.ts';
import { createEngine, type Engine } from '../engine.ts';
import { createMutations, type Mutations } from '../mutations.ts';
import { SimServer } from './sim-server.ts';

let counter = 0;

export interface Client {
  r: Replica;
  engine: Engine;
  m: Mutations;
  notices: string[];
  /** Notes that came with a notice, because they have no other place to stay. */
  handedBack: string[];
  close(): Promise<void>;
}

const newPerson = () => `user-${++counter}-${Math.random().toString(36).slice(2)}`;

export interface ClientOptions {
  /** Every action takes a millisecond, because the server takes only a later one. */
  now?: () => number;
  /** Two clients of one person are two tabs. */
  userId?: string;
  /** Milliseconds until a request counts as lost. Only a test in which some hang needs this short. */
  patience?: number;
}

export async function newClient(
  server: SimServer,
  { now = () => (server.now += 1), userId = newPerson(), patience = 10_000 }: ClientOptions = {},
): Promise<Client> {
  const r = await openUserReplica(userId);
  const notices: string[] = [];
  const handedBack: string[] = [];
  const engine = createEngine({
    replica: r,
    fetch: (...a) => server.fetch(...a),
    base: 'http://doppio.test',
    notice(message, note) {
      notices.push(message);
      if (note) handedBack.push(note);
    },
    random: () => 0,
    patience: { quiet: patience, visiting: patience, sending: patience },
    recheckMs: 1,
  });
  const m = createMutations(r, () => {}, now);
  return {
    r,
    engine,
    m,
    notices,
    handedBack,
    async close() {
      engine.stop();
      closeReplica(r);
      await deleteReplica(userId);
    },
  };
}

export async function replicaSnapshot(r: Replica) {
  const sort = <T extends { id: string }>(xs: T[]) => xs.sort((a, b) => a.id.localeCompare(b.id));
  return {
    documents: sort(await r.db.getAll('documents')),
    highlights: sort(await r.db.getAll('highlights')),
    subscriptions: sort(await r.db.getAll('subscriptions')),
  };
}

export function mulberry32(seed: number): () => number {
  let a = seed;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
