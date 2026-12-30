/** Rounding recovers the index even when its fraction was rounded down to five decimal places. */
export const scanPage = (progress: number, count: number) =>
  progress >= 1 || count <= 0 ? 0 : Math.max(0, Math.min(count - 1, Math.round(progress * count)));
