import { expect, type Page } from '@playwright/test';

interface Seen {
  role: string;
  name: string;
  value: string;
  node: number;
  focused: boolean;
  checked: boolean;
}

/**
 * The highlighter on a page, as a screen reader finds it and a mouse presses it. Its shadow root is
 * closed, so neither the page nor Playwright can look inside.
 */
export async function highlighterOn(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  const all = async (): Promise<Seen[]> => {
    // The note is in a frame of its own.
    const { frameTree } = await cdp.send('Page.getFrameTree');
    const trees = [frameTree, ...(frameTree.childFrames ?? [])].map(({ frame }) => cdp.send('Accessibility.getFullAXTree', { frameId: frame.id }).catch(() => ({ nodes: [] })));
    return (await Promise.all(trees))
      .flatMap(({ nodes }) => nodes)
      .filter((n) => !n.ignored && n.backendDOMNodeId)
      .map((n) => {
        const is = (name: string) => n.properties?.find((p) => p.name === name)?.value.value;
        return { role: n.role?.value, name: n.name?.value ?? '', value: n.value?.value ?? '', node: n.backendDOMNodeId!, focused: !!is('focused'), checked: is('checked') === 'true' };
      });
  };
  const find = async (role: string, name?: string) => (await all()).find((n) => n.role === role && (name === undefined || n.name === name));
  const boxOf = async (node: number) => {
    const { model } = await cdp.send('DOM.getBoxModel', { backendNodeId: node });
    const [left, top, , , right, bottom] = model.border as [number, number, number, number, number, number];
    return { left, top, right, bottom, width: right - left, height: bottom - top };
  };
  const see = async (role: string, name?: string): Promise<Seen> => {
    await expect.poll(async () => !!(await find(role, name)), { message: `${role} ${name ?? ''} is there` }).toBe(true);
    return (await find(role, name))!;
  };
  /** Where these words are on the page. */
  const placeOf = (words: string, nth = 0) =>
    page.evaluate(
      ([words, nth]) => {
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        for (let left = nth; walker.nextNode(); ) {
          const node = walker.currentNode as Text;
          const at = node.data.indexOf(words);
          if (at < 0 || !node.parentElement!.checkVisibility() || left--) continue;
          const range = document.createRange();
          range.setStart(node, at);
          range.setEnd(node, at + words.length);
          if (node.parentElement!.getBoundingClientRect().bottom > innerHeight || range.getBoundingClientRect().top < 0) node.parentElement!.scrollIntoView({ block: 'center' });
          const rects = [...range.getClientRects()];
          const [first, last] = [rects[0]!, rects.at(-1)!];
          return { left: first.left, right: last.right, top: first.top, bottom: last.bottom, firstY: first.top + first.height / 2, lastY: last.top + last.height / 2, x: first.left + first.width / 2 };
        }
        throw new Error(`the page does not show ${words}`);
      },
      [words, nth] as const,
    );

  return {
    see,
    find,
    boxOf,
    placeOf,
    async box(role: string, name?: string) {
      return boxOf((await see(role, name)).node);
    },
    async press(role: string, name: string) {
      const { node } = await see(role, name);
      await cdp.send('DOM.scrollIntoViewIfNeeded', { backendNodeId: node });
      const { left, top, width, height } = await boxOf(node);
      await page.mouse.click(left + width / 2, top + height / 2);
    },
    /** Drag the mouse over the page, from the start of the first words to the end of the last. */
    async select(from: string, to = from, nth = 0) {
      const start = await placeOf(from, nth);
      const end = await placeOf(to, nth);
      await page.mouse.move(start.left + 0.5, start.firstY);
      await page.mouse.down();
      await page.mouse.move(end.right + 1, end.lastY, { steps: 5 });
      await page.mouse.up();
    },
    async clickOn(words: string) {
      const { x, firstY } = await placeOf(words);
      await page.mouse.click(x, firstY);
    },
    /** What is painted, by ink. */
    painted: () =>
      page.evaluate(() => {
        const out: Record<string, string[]> = {};
        for (const [name, highlight] of CSS.highlights as unknown as Map<string, Set<Range>>) {
          const words = [...highlight].map((r) => r.toString());
          if (words.length) out[name.replace('doppio-', '')] = words;
        }
        return out;
      }),
    async text(role: string, name?: string) {
      return (await see(role, name)).name;
    },
    /** All that it says to the person, in one string. */
    says: async () => (await all()).filter((n) => n.role === 'StaticText' || n.role === 'alert' || n.role === 'status').map((n) => n.name).join('\n'),
    barIsOpen: async () => !!(await find('toolbar', 'Highlight the selection')),
    editorIsOpen: async () => !!(await find('dialog', 'Edit highlight')),
  };
}
export type Highlighter = Awaited<ReturnType<typeof highlighterOn>>;
