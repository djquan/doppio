// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { listHere, route, setListHere, spot, startRouter } from './router.ts';

it('an Inbox that finishes loading during Back cannot overwrite the previous screen', async () => {
  history.replaceState({ depth: 2 }, '', '#/highlights?tag=sea');
  history.pushState({ depth: 3 }, '', '#/inbox');
  const stop = startRouter();
  try {
    setListHere('inbox');
    expect(listHere()).toBe('inbox');
    const arrived = new Promise<void>((resolve) => window.addEventListener('hashchange', () => resolve(), { once: true }));
    // Back changes the address before the router gets the hashchange event.
    window.addEventListener('popstate', () => setListHere('inbox'), { once: true });
    history.back();
    await arrived;
    expect(route.get()).toEqual({ name: 'highlights', tag: 'sea' });
    expect(spot()).toEqual({ name: '2 #/highlights?tag=sea', again: true });
    expect(listHere()).toBeUndefined();
  } finally {
    stop();
  }
});
