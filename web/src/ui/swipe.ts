import type { Attachment } from 'svelte/attachments';

/** Phones take swipes that start here as "go back". */
const EDGE = 20;
const START = 10;

/** Sideways swipes of a finger. The element needs `touch-action: pan-y`, so the page still scrolls. */
export function swipe(on: { move?: (dx: number) => void; end: (dx: number) => void }): Attachment<HTMLElement> {
  return (node) => {
    let from: { id: number; x: number; y: number } | null = null;
    let dx = 0;
    let going = false;
    let swallow = false;

    const down = (e: PointerEvent) => {
      swallow = false;
      if (e.pointerType !== 'touch' || !e.isPrimary || e.clientX < EDGE || e.clientX > innerWidth - EDGE) return;
      from = { id: e.pointerId, x: e.clientX, y: e.clientY };
      going = false;
      dx = 0;
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId !== from?.id) return;
      dx = e.clientX - from.x;
      if (!going) {
        if (Math.abs(dx) < START || Math.abs(dx) <= Math.abs(e.clientY - from.y)) return;
        going = true;
        node.setPointerCapture(e.pointerId);
      }
      on.move?.(dx);
    };
    const end = (e: PointerEvent) => {
      if (e.pointerId !== from?.id) return;
      from = null;
      if (!going) return;
      swallow = e.type === 'pointerup';
      on.end(swallow ? dx : 0);
    };
    const click = (e: MouseEvent) => {
      if (!swallow) return;
      swallow = false;
      e.preventDefault();
      e.stopPropagation();
    };

    node.addEventListener('pointerdown', down);
    node.addEventListener('pointermove', move);
    node.addEventListener('pointerup', end);
    node.addEventListener('pointercancel', end);
    node.addEventListener('click', click, true);
    return () => {
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointermove', move);
      node.removeEventListener('pointerup', end);
      node.removeEventListener('pointercancel', end);
      node.removeEventListener('click', click, true);
    };
  };
}
