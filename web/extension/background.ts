import { isKindleMessage } from './kindle/messages.ts';
import { watchKindle } from './kindle/control.ts';
import { save, type Saved, type SaveRequest } from './save.ts';

// Only the extension's own pages may read the token.
void chrome.storage.local.setAccessLevel({ accessLevel: 'TRUSTED_CONTEXTS' });

/** Saving happens here and not in the popup, because the popup is gone as soon as it loses focus. */
chrome.runtime.onMessage.addListener((message, _sender, reply) => {
  if (isKindleMessage(message)) return;
  const request = message as SaveRequest;
  void save(request)
    .catch((e): Saved => ({ ok: false, why: 'refused', message: String(e) }))
    .then(async (saved) => {
      // Seen when the popup is not there to say it. The popup takes it away.
      if (!saved.ok) await chrome.action.setBadgeText({ tabId: request.tabId, text: '!' }).catch(() => {});
      reply(saved);
    });
  return true;
});

watchKindle();

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === 'install') void chrome.runtime.openOptionsPage();
});
