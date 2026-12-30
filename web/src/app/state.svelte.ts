import type { ApiFailure } from '../api/client.ts';
import type { User } from '../api/types.ts';
import type { Trouble } from '../replica/db.ts';
import type { Replica } from '../replica/replica.ts';
import type { Engine, SyncStatus } from '../sync/engine.ts';
import type { Mutations } from '../sync/mutations.ts';

export type Phase = 'boot' | 'unreachable' | 'setup' | 'login' | 'ready';

class App {
  phase = $state<Phase>('boot');
  user = $state.raw<User | null>(null);
  replica = $state.raw<Replica | null>(null);
  engine = $state.raw<Engine | null>(null);
  mutations = $state.raw<Mutations | null>(null);
  /** Hide deleted articles from search while the server still knows about them. */
  deleted = $state.raw<ReadonlySet<string>>(new Set());
  failure = $state.raw<ApiFailure | null>(null);
  status = $state.raw<SyncStatus>({ phase: 'idle', pending: 0, storageFull: false, lastSyncedAt: null, ready: false });
  /** Set while the copy on this device cannot be used. */
  trouble = $state<Trouble | null>(null);
  /** Set when the session ended while changes were waiting. */
  signedOut = $state(false);
}

export const app = new App();
