import type { Site } from './sites.ts';
import type { Outcome, Progress } from './state.ts';
import type { Job } from './sync.ts';

/** What the parts of the extension tell each other about Kindle. `kindle` tells them from the rest. */
export type KindleMessage =
  | { kindle: 'connect'; site: Site }
  | { kindle: 'disconnect' }
  | { kindle: 'sync'; everything: boolean }
  /** The person opened their notebook, and it shows their books. */
  | { kindle: 'visited' }
  | { kindle: 'run'; job: Job }
  | { kindle: 'progress'; progress: Progress }
  | { kindle: 'done'; outcome: Outcome };

export const isKindleMessage = (message: unknown): message is KindleMessage => typeof message === 'object' && message !== null && 'kindle' in message;

export const tellKindle = (message: KindleMessage) => chrome.runtime.sendMessage<void>(message).catch(() => {});
