import { isKindleMessage, tellKindle } from './messages.ts';
import { syncKindle } from './sync.ts';

/** A page nobody sees. Chrome's worker cannot parse HTML, and Chrome ends it before a long sync is done. */
chrome.runtime.onMessage.addListener((message) => {
  if (!isKindleMessage(message) || message.kindle !== 'run') return;
  void syncKindle(message.job, (progress) => void tellKindle({ kindle: 'progress', progress })).then((outcome) => tellKindle({ kindle: 'done', outcome }));
});
