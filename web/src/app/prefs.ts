import { store } from '../lib/store.ts';

export interface Reading {
  theme: 'system' | 'light' | 'dark';
  size: 's' | 'm' | 'l' | 'xl';
  width: 'narrow' | 'normal' | 'wide';
  /** Where to go after moving the article that is open. */
  after: 'list' | 'next';
}

const KEY = 'doppio.reading';
const defaults: Reading = { theme: 'system', size: 'm', width: 'normal', after: 'list' };

function load(): Reading {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') };
  } catch {
    return defaults;
  }
}

export const reading = store<Reading>(load());

function apply(p: Reading): void {
  const root = document.documentElement;
  if (p.theme === 'system') delete root.dataset.theme;
  else root.dataset.theme = p.theme;
  root.dataset.size = p.size;
  root.dataset.width = p.width;
}

export function setReading(patch: Partial<Reading>): void {
  const next = { ...reading.get(), ...patch };
  reading.set(next);
  localStorage.setItem(KEY, JSON.stringify(next));
  apply(next);
}

export function initPrefs(): void {
  apply(reading.get());
}

const INK = 'doppio.ink';
export function lastInk(): 'yellow' | 'green' | 'blue' | 'pink' {
  const v = localStorage.getItem(INK);
  return v === 'green' || v === 'blue' || v === 'pink' ? v : 'yellow';
}
export function rememberInk(ink: string): void {
  localStorage.setItem(INK, ink);
}
