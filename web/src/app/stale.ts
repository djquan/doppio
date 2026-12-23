import { settle, STATUS } from '../api/client.ts';
import { publicApi } from './identity.ts';
import { TYPED } from './keys.ts';

/** The build this tab already reloaded from, so a reload that does not help is not repeated. */
const RELOADED = 'doppio.reloaded-from';

const typing = () =>
  [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(TYPED)].some((el) => el.value !== el.defaultValue);

/**
 * Part of this build is gone, as after an update. Load the current one, unless that would lose
 * something typed, the server is away, or it was tried before.
 */
export async function reloadForUpdate(): Promise<void> {
  if (sessionStorage.getItem(RELOADED) === import.meta.url) return;
  const status = await settle(publicApi.GET('/api/v1/status'), STATUS);
  if (!status.ok || typing()) return;
  sessionStorage.setItem(RELOADED, import.meta.url);
  location.reload();
}
