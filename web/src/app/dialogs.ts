import { store } from '../lib/store.ts';
import { forgetSharedFiles, type SharedPage } from './share.ts';

export const saveDialog = store<{ open: boolean; shared?: boolean; files?: File[] } & SharedPage>({ open: false, url: '' });
export const helpDialog = store(false);
/** An article that is about to be deleted, and what does it once the person said yes. */
export const deleteDialog = store<{ title: string; highlights: number; fromKindle: boolean; run: () => void } | null>(null);

export const openSave = (url = '') => saveDialog.set({ open: true, url });
export const openFiles = (files: File[], shared = false) => saveDialog.set({ open: true, shared, url: '', files });

/** A share stays in the address until the dialog closes, so it survives a sign in and a reload. */
export const openShared = (page: SharedPage) => saveDialog.set({ open: true, shared: true, ...page });

export function closeSave(): void {
  saveDialog.set({ open: false, url: '' });
  void forgetSharedFiles(location.search);
  if (location.search) history.replaceState(history.state, '', location.pathname + location.hash);
}

/** A file may still be loading when another tab changes accounts. */
export function resetDialogs(): void {
  if (saveDialog.get().open || new URLSearchParams(location.search).has('files')) closeSave();
  deleteDialog.set(null);
  helpDialog.set(false);
}
