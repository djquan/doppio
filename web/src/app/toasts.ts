import { store } from '../lib/store.ts';

export interface Toast {
  id: number;
  text: string;
  action?: { label: string; run: () => void };
}

export const toasts = store<Toast[]>([]);
let next = 1;

export function toast(text: string, action?: Toast['action'], ms = action ? 9000 : 5000): void {
  const id = next++;
  toasts.update((t) => [...t.slice(-2), { id, text, action }]);
  setTimeout(() => dismiss(id), ms);
}

export function dismiss(id: number): void {
  toasts.update((t) => t.filter((x) => x.id !== id));
}
