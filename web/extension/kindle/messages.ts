import type { Site } from './sites.ts';
import type { Outcome, Progress, Reading } from './state.ts';

/** What the parts of the extension tell each other about Kindle. `kindle` tells them from the rest. */
export type KindleMessage =
  /** The owner is who the page shows. Another tab may have connected someone else since. */
  | { kindle: 'connect'; site: Site; owner: string }
  | { kindle: 'disconnect' }
  | { kindle: 'sync'; everything: boolean }
  /** The settings are open. */
  | { kindle: 'opened' }
  /** The person opened their notebook, and it shows their books. */
  | { kindle: 'visited' }
  /** The hidden page asks what to read. */
  | { kindle: 'ready' }
  | { kindle: 'progress'; id: string; progress: Progress }
  | { kindle: 'done'; id: string; outcome: Outcome };

export const isKindleMessage = (message: unknown): message is KindleMessage => typeof message === 'object' && message !== null && 'kindle' in message;

export const tellKindle = (message: KindleMessage) => chrome.runtime.sendMessage<Reading | null | undefined>(message).catch(() => null);
