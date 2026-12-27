import { MediaQuery } from 'svelte/reactivity';

/** Tabs along the bottom, a column of icons, or a sidebar with the feeds in it. */
export type NavKind = 'tabs' | 'rail' | 'sidebar';

// The rail and list grow with the browser font. Keep the pixel minimum for smaller fonts.
const rail = new MediaQuery('(min-width: 640px) and (min-width: 40rem)');
const sidebar = new MediaQuery('(min-width: 1200px) and (min-width: 75rem)');
/** A phone on its side is wide enough for two panes, and much too low. */
const split = new MediaQuery('(min-width: 800px) and (min-width: 50rem) and (min-height: 480px)');
const touch = new MediaQuery('(pointer: coarse)');

/** The shape of the window, decided here and nowhere else. */
export const layout = {
  get nav(): NavKind {
    return sidebar.current ? 'sidebar' : rail.current ? 'rail' : 'tabs';
  },
  /** Is there room for a list beside the open article? */
  get split() {
    return split.current;
  },
  /** Fingers reach the bottom of the screen more easily than the top. */
  get touch() {
    return touch.current;
  },
};
