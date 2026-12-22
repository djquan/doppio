import { onMount } from 'svelte';
import type { Document, Location } from '../api/types.ts';
import { offer, recallFocus, rememberFocus } from '../app/keyctx.ts';
import { go } from '../app/router.ts';
import { changeAndSay } from './change.ts';

export interface ListFocus {
  readonly focusedId: string | null;
  focus(id: string): void;
  relocate(id: string, to: Location): void;
  /** Put a moved article back. */
  undo(id: string): void;
}

/** Keyboard focus for a list of documents, shared by the inbox-like screens and the feed. */
export function listFocus(screen: Location, navigable: () => Document[], all: () => Document[]): ListFocus {
  let focusedId = $state<string | null>(recallFocus(screen) ?? null);

  $effect(() => {
    if (focusedId && !all().some((d) => d.id === focusedId)) focusedId = null;
  });

  function focus(id: string) {
    focusedId = id;
    rememberFocus(screen, id);
  }

  /** Real focus follows, so Enter opens the row and a screen reader reads it. */
  function moveTo(id: string) {
    focus(id);
    queueMicrotask(() => {
      const row = document.querySelector(`[data-id="${CSS.escape(id)}"]`);
      row?.querySelector<HTMLElement>('a')?.focus({ preventScroll: true });
      row?.scrollIntoView({ block: 'nearest' });
    });
  }

  function move(delta: 1 | -1) {
    const ids = navigable().map((d) => d.id);
    if (!ids.length) return;
    const i = focusedId ? ids.indexOf(focusedId) : -1;
    moveTo(ids[Math.min(ids.length - 1, Math.max(0, i + delta))]!);
  }

  const before = new Map<string, Pick<Document, 'location' | 'seen'>>();

  function relocate(id: string, to: Location) {
    const doc = all().find((d) => d.id === id);
    if (!doc) return;
    before.set(id, { location: doc.location, seen: doc.seen });
    const said = { archive: 'Archived.', later: 'Saved for later.', inbox: 'Moved to inbox.', feed: 'Moved.' }[to];
    void changeAndSay((m) => m.moveDocument(id, to), said, { label: 'Undo', run: () => undo(id) });
  }

  function undo(id: string) {
    void changeAndSay((m) => m.undoMove(id, before.get(id) ?? { location: screen }));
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
          if (nextId) moveTo(nextId);
        },
        toggleSeen() {
          const d = all().find((x) => x.id === focusedId);
          if (d) void changeAndSay((m) => m.setSeen([d.id], !d.seen));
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
    undo,
  };
}
