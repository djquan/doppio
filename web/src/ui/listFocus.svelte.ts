import { onMount } from 'svelte';
import type { Document, Location } from '../api/types.ts';
import { offer, recallFocus, rememberFocus } from '../app/keyctx.ts';
import { go } from '../app/router.ts';
import { app } from '../app/session.svelte.ts';
import { toast } from '../app/toasts.ts';

export interface ListFocus {
  readonly focusedId: string | null;
  focus(id: string): void;
  relocate(id: string, to: Location, from?: Location): void;
}

/** Keyboard focus for a list of documents, shared by the inbox-like screens and the feed. */
export function listFocus(screen: string, navigable: () => Document[], all: () => Document[]): ListFocus {
  let focusedId = $state<string | null>(recallFocus(screen) ?? null);

  $effect(() => {
    if (focusedId && !all().some((d) => d.id === focusedId)) focusedId = null;
  });

  function focus(id: string) {
    focusedId = id;
    rememberFocus(screen, id);
  }

  function move(delta: 1 | -1) {
    const ids = navigable().map((d) => d.id);
    if (!ids.length) return;
    const i = focusedId ? ids.indexOf(focusedId) : -1;
    const next = ids[Math.min(ids.length - 1, Math.max(0, i + delta))]!;
    focus(next);
    queueMicrotask(() => document.querySelector(`[data-id="${next}"]`)?.scrollIntoView({ block: 'nearest' }));
  }

  function relocate(id: string, to: Location, from?: Location) {
    const doc = all().find((d) => d.id === id);
    if (!doc || !app.mutations) return;
    const back = from ?? doc.location;
    void app.mutations.moveDocument(id, to);
    const said = { archive: 'Archived', later: 'Saved for later', inbox: 'Moved to inbox', feed: 'Moved' }[to];
    toast(`${said}.`, { label: 'Undo', run: () => void app.mutations?.moveDocument(id, back) });
  }

  onMount(() =>
    offer({
      list: {
        move,
        open() {
          if (focusedId) go(`#/read/${focusedId}`);
        },
        move_to(to) {
          if (!focusedId) return;
          const ids = navigable().map((d) => d.id);
          const i = ids.indexOf(focusedId);
          const doc = navigable()[i];
          if (!doc || doc.location === to) return;
          relocate(focusedId, to);
          const nextId = ids[i + 1] ?? ids[i - 1] ?? null;
          if (nextId) focus(nextId);
        },
        toggleSeen() {
          const d = all().find((x) => x.id === focusedId);
          if (d) void app.mutations?.setSeen([d.id], !d.seen);
        },
      },
    }),
  );

  return {
    get focusedId() {
      return focusedId;
    },
    focus,
    relocate,
  };
}
