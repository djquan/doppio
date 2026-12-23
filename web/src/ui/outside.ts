import type { Attachment } from 'svelte/attachments';

/**
 * A press beside an open dialog. It counts when the finger or the button comes up: a dialog that
 * closes any sooner lets the rest of the press through to the page below.
 */
export function pressOutside(run: () => void): Attachment<HTMLDialogElement> {
  return (dialog) => {
    let began = false;
    const outside = (e: MouseEvent) => {
      if (e.target !== dialog) return false;
      const box = dialog.getBoundingClientRect();
      return e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom;
    };
    const down = (e: PointerEvent) => (began = outside(e));
    const click = (e: MouseEvent) => began && outside(e) && run();
    dialog.addEventListener('pointerdown', down);
    dialog.addEventListener('click', click);
    return () => {
      dialog.removeEventListener('pointerdown', down);
      dialog.removeEventListener('click', click);
    };
  };
}
