import { store } from '../lib/store.ts';
import type { SharedPage } from './share.ts';

export const saveDialog = store<{ open: boolean; shared?: boolean } & SharedPage>({ open: false, url: '' });
export const helpDialog = store(false);

export const openSave = (url = '') => saveDialog.set({ open: true, url });

/** A share stays in the address until the dialog closes, so it survives a sign in and a reload. */
export const openShared = (page: SharedPage) => saveDialog.set({ open: true, shared: true, ...page });

export function closeSave(): void {
  saveDialog.set({ open: false, url: '' });
  if (location.search) history.replaceState(history.state, '', location.pathname + location.hash);
}
