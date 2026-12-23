import { store } from '../lib/store.ts';

export interface Reading {
  theme: 'system' | 'light' | 'dark';
  size: 's' | 'm' | 'l' | 'xl';
  width: 'narrow' | 'normal' | 'wide' | 'full';
  /** Where to go after moving the article that is open. */
  after: 'list' | 'next';
  /** Keep the list beside the open article, where there is room for both. */
  beside: boolean;
}

export const THEMES = [['system', 'Device'], ['light', 'Light'], ['dark', 'Dark']] as const satisfies [Reading['theme'], string][];
export const SIZES = [['s', 'Small'], ['m', 'Medium'], ['l', 'Large'], ['xl', 'Largest']] as const satisfies [Reading['size'], string][];
export const WIDTHS = [['narrow', 'Narrow'], ['normal', 'Normal'], ['wide', 'Wide'], ['full', 'Full']] as const satisfies [Reading['width'], string][];

const KEY = 'doppio.reading';
const defaults: Reading = { theme: 'system', size: 'm', width: 'normal', after: 'list', beside: true };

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

/** The next smaller or larger one, until there is none. */
export function stepReading(what: 'size' | 'width', by: 1 | -1): void {
  const all = (what === 'size' ? SIZES : WIDTHS).map(([v]) => v);
  const to = all[all.findIndex((v) => v === reading.get()[what]) + by];
  if (to) setReading({ [what]: to });
}

export function initPrefs(): void {
  apply(reading.get());
}

const AS_PAGES = 'doppio.as-pages';
const PAGED = 200;

/** The PDFs that this person reads page by page and not as text, the last ones first. */
function paged(): string[] {
  try {
    const ids: unknown = JSON.parse(localStorage.getItem(AS_PAGES) ?? '[]');
    return Array.isArray(ids) ? ids.map(String) : [];
  } catch {
    return [];
  }
}
export const readsAsPages = (id: string): boolean => paged().includes(id);
export function rememberAsPages(id: string, yes: boolean): void {
  const others = paged().filter((i) => i !== id);
  localStorage.setItem(AS_PAGES, JSON.stringify((yes ? [id, ...others] : others).slice(0, PAGED)));
}

const INK = 'doppio.ink';
export function lastInk(): 'yellow' | 'green' | 'blue' | 'pink' {
  const v = localStorage.getItem(INK);
  return v === 'green' || v === 'blue' || v === 'pink' ? v : 'yellow';
}
export function rememberInk(ink: string): void {
  localStorage.setItem(INK, ink);
}
