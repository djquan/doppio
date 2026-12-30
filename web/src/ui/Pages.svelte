<script lang="ts">
  import { tick } from 'svelte';
  import type { FilePage } from '../api/types.ts';
  import { trimmed, type Placement, type Span } from '../reader/anchor.ts';
  import { widthOf } from '../reader/letters.ts';
  import { discardDamagedImage } from '../replica/images.ts';

  /**
   * The pages of a PDF as they were printed. On each picture lie the lines of the text, unseen, so
   * that words can be selected and highlights painted. A line knows its place in the text, which
   * makes a highlight here the same as one in the text.
   */
  interface Props {
    pages: FilePage[];
    text: string;
    placements: Placement[];
    onresize: () => void;
    onlost: () => void;
  }
  let { pages, text, placements, onresize, onlost }: Props = $props();

  /** Lines are laid out on a page this wide, which is then scaled to the size on screen. */
  const WIDE = 1000;

  let root = $state<HTMLElement>();
  let near = $state.raw<ReadonlySet<number>>(new Set());
  let missing = $state.raw<ReadonlySet<number>>(new Set());
  let wide = $state(WIDE);

  async function failed(index: number, path: string) {
    const offline = !navigator.onLine;
    if (await discardDamagedImage(path)) onlost();
    missing = new Set([...missing, index]);
    if (offline && navigator.onLine) {
      await tick();
      retry(index);
    }
  }

  function retry(index: number) {
    const remaining = new Set(missing);
    remaining.delete(index);
    missing = remaining;
  }

  const sheets = () => Array.from(root!.children) as HTMLElement[];
  const paper = (i: number) => sheets()[i]!.firstElementChild as HTMLElement;

  $effect(() => {
    const el = root;
    if (!el) return;
    const seen = new IntersectionObserver(
      (entries) => {
        const next = new Set(near);
        for (const e of entries) {
          const i = Number((e.target as HTMLElement).dataset.page);
          if (e.isIntersecting) next.add(i);
          else if (!holdsSelection(e.target)) next.delete(i);
        }
        near = next;
      },
      { rootMargin: '100% 0px' },
    );
    for (const sheet of el.children) seen.observe(sheet);
    const sized = new ResizeObserver(() => {
      wide = el.clientWidth;
      onresize();
    });
    sized.observe(el);
    return () => {
      seen.disconnect();
      sized.disconnect();
    };
  });

  function holdsSelection(sheet: Element): boolean {
    const s = getSelection();
    return !!s && !s.isCollapsed && s.containsNode(sheet, true);
  }

  const highOf = (page: FilePage) => (WIDE * page.height) / page.width;
  /** Each line in the plain font of the system, stretched to be as wide as what is printed. */
  function setLines(page: FilePage) {
    const high = highOf(page);
    return page.lines.map((line) => {
      const [size, letters] = [line.height * high, line.height * high * 0.8];
      return { ...line, left: line.x * WIDE, top: line.y * high, size, letters, stretch: (line.width * WIDE) / widthOf(text.slice(line.start, line.end), letters) };
    });
  }

  interface Piece {
    text: string;
    mark?: Placement;
    /** Tab stops at the first piece of a highlight only. */
    first?: boolean;
  }
  function pieces({ start, end }: Span): Piece[] {
    const on = placements.filter((p) => p.start < end && p.end > start);
    const cuts = [...new Set([start, end, ...on.flatMap((p) => [Math.max(start, p.start), Math.min(end, p.end)])])].sort((a, b) => a - b);
    return cuts.slice(1).map((to, i) => {
      const from = cuts[i]!;
      const mark = on.findLast((p) => p.start <= from && p.end >= to);
      return { text: text.slice(from, to), mark, first: mark?.start === from };
    });
  }

  function offsetIn(line: Element, node: Node, offset: number): number {
    const before = document.createRange();
    before.selectNodeContents(line);
    before.setEnd(node, offset);
    return Number((line as HTMLElement).dataset.start) + before.toString().length;
  }

  export function spanOf(range: Range): Span | null {
    if (!root?.contains(range.commonAncestorContainer)) return null;
    const lines = Array.from(root.querySelectorAll<HTMLElement>('.line')).filter((l) => range.intersectsNode(l));
    const [first, last] = [lines[0], lines.at(-1)];
    if (!first || !last) return null;
    const start = first.contains(range.startContainer) ? offsetIn(first, range.startContainer, range.startOffset) : Number(first.dataset.start);
    const end = last.contains(range.endContainer) ? offsetIn(last, range.endContainer, range.endOffset) : Number(last.dataset.end);
    return trimmed(text, { start, end });
  }

  /** The line that holds a position in the text, or the one before it. */
  function lineOf(offset: number): { page: number; line: FilePage['lines'][number] } | null {
    let best: ReturnType<typeof lineOf> = null;
    pages.forEach(({ lines }, page) => {
      for (const line of lines) if (line.start <= offset && (!best || line.start > best.line.start)) best = { page, line };
    });
    return best ?? (pages[0]?.lines[0] ? { page: 0, line: pages[0].lines[0] } : null);
  }

  /** How far down the screen a position in the text is. */
  export function topOf(offset: number): number | null {
    const at = lineOf(offset);
    if (!at || !root) return null;
    const box = paper(at.page).getBoundingClientRect();
    return box.top + at.line.y * box.height;
  }

  /** Have the text of the page with this position there, before a highlight on it is looked for. */
  export async function ready(offset: number): Promise<void> {
    const at = lineOf(offset);
    if (!at || near.has(at.page)) return;
    near = new Set([...near, at.page]);
    await tick();
  }

  /** The position in the text of the line at this height on the screen. Of two columns, the first. */
  export function offsetAt(y: number): number | null {
    if (!root) return null;
    const page = sheets().findLastIndex((s) => s.getBoundingClientRect().top <= y);
    for (let i = Math.max(0, page); i >= 0; i--) {
      const box = paper(i).getBoundingClientRect();
      const { lines } = pages[i]!;
      const line = lines.find((l) => box.top + (l.y + l.height) * box.height >= y) ?? lines.at(-1);
      if (line) return line.start;
    }
    return null;
  }

  /** What keeps its place on the screen when the width changes. */
  export const landmarks = (): Element[] => (root ? sheets() : []);
  export const tops = (): Map<string, number | null> => new Map(placements.map((p) => [p.id, topOf(p.start)]));
  /** Paragraphs cannot be told apart here. */
  export const step = (delta: 1 | -1): void => scrollBy(0, delta * innerHeight * 0.6);
</script>

<svelte:window ononline={() => (missing = new Set())} />

<div class="pages" bind:this={root} style:--fit={wide / WIDE}>
  {#each pages as page, i (i)}
    <section data-page={i} aria-label="Page {i + 1} of {pages.length}">
      <div class="paper" style:aspect-ratio="{page.width} / {page.height}">
        {#if missing.has(i)}
          <div class="gone">
            <p>This page is not saved on this device.</p>
            <button type="button" class="btn small" onclick={() => retry(i)}>Retry download</button>
          </div>
        {:else}
          <img src={page.image_url} alt={page.lines.length ? '' : `Page ${i + 1}, a picture without text`} loading="lazy" decoding="async" draggable="false" onerror={() => failed(i, page.image_url)} />
        {/if}
        {#if near.has(i)}
          <div class="layer" style:width="{WIDE}px" style:height="{highOf(page)}px">
            {#each setLines(page) as line (line.start)}
              <div class="line" data-start={line.start} data-end={line.end} style:left="{line.left}px" style:top="{line.top}px" style:height="{line.size}px" style:line-height="{line.size}px" style:font-size="{line.letters}px" style:transform="scaleX({line.stretch})">{#each pieces(line) as p, k (k)}{#if p.mark}<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_to_interactive_role --><mark class="hl" data-hid={p.mark.id} data-ink={p.mark.color} role="button" aria-describedby="mark-hint" tabindex={p.first ? 0 : -1}>{p.text}</mark>{:else}{p.text}{/if}{/each}</div>
            {/each}
          </div>
        {/if}
      </div>
      <p class="n num" aria-hidden="true">{i + 1} of {pages.length}</p>
    </section>
  {/each}
</div>

<style>
  .paper { position: relative; isolation: isolate; overflow: hidden; background: #fff; border-radius: 0.2rem; box-shadow: 0 0 0 1px var(--rule); }
  img { display: block; width: 100%; height: 100%; user-select: none; -webkit-user-select: none; }
  .gone { position: relative; z-index: 1; padding: 2rem 1.2rem; color: #4d5b58; max-width: 26rem; margin-inline: auto; }
  .n { text-align: center; font-size: 0.82rem; color: var(--steel); padding: 0.4rem 0 1.4rem; }
  .layer { position: absolute; left: 0; top: 0; transform: scale(var(--fit)); transform-origin: 0 0; font-family: sans-serif; color: transparent; mix-blend-mode: multiply; }
  .line { position: absolute; white-space: pre; transform-origin: 0 0; cursor: text; }
  .line ::selection, .line::selection { background: rgb(18 70 61 / 0.3); color: transparent; }
  /* The page stays white in the dark, so its highlights keep the inks of the light theme. */
  mark { --ink-yellow: #f2d65e; --ink-green: #bfe3b4; --ink-blue: #bcd8f0; --ink-pink: #f6c5d5; background: var(--ink-bg); color: transparent; cursor: pointer; }
  mark[data-ink='yellow'] { --ink-bg: var(--ink-yellow); }
  mark[data-ink='green'] { --ink-bg: var(--ink-green); }
  mark[data-ink='blue'] { --ink-bg: var(--ink-blue); }
  mark[data-ink='pink'] { --ink-bg: var(--ink-pink); }
  mark:focus-visible { outline: 3px solid #12463d; }
  mark:global([data-flash]) { animation: flash 1.2s ease-out; }
  @keyframes flash { from { box-shadow: 0 0 0 0.4em #12463d; } to { box-shadow: 0 0 0 0.4em transparent; } }
</style>
