let pen: CanvasRenderingContext2D | null | undefined;

/** How wide a text is in the plain font of the system. Never zero, so one can divide by it. */
export function widthOf(text: string, size: number): number {
  pen ??= document.createElement('canvas').getContext('2d');
  if (!pen) return 1;
  pen.font = `${size}px sans-serif`;
  return pen.measureText(text).width || 1;
}
