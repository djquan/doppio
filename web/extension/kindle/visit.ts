import type { KindleMessage } from './messages.ts';

/** Runs in the person's own notebook tab, and reads nothing but that they are signed in. */
if (document.querySelector('.kp-notebook-library-each-book')) void chrome.runtime.sendMessage({ kindle: 'visited' } satisfies KindleMessage);
