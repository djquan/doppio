import { store } from '../lib/store.ts';

export const saveDialog = store<{ open: boolean; url: string }>({ open: false, url: '' });
export const helpDialog = store(false);

export const openSave = (url = '') => saveDialog.set({ open: true, url });
