<script lang="ts">
  import { untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { discardDamagedImage } from '../replica/images.ts';
  import type { ContentRow } from '../replica/db.ts';
  import { blockOf, blockSpan, blocksOf, offsetOnLine, paintMarks, rangeAt, spanOfRange, spansOf, wrapMarks, type Placement, type Span } from '../reader/anchor.ts';
  import { headingsOf, type Heading } from '../reader/contents.ts';
  import { lastAbove } from '../reader/place.svelte.ts';

  /** The text of an article, with its highlights painted in it. */
  interface Props {
    row: ContentRow | undefined;
    placements: Placement[];
    hidden: boolean;
    el?: HTMLElement;
    onlost: () => void;
    onrender: (body: { text: string; headings: Heading[] }) => void;
  }
  let { row, placements, hidden, el = $bindable(), onrender, onlost }: Props = $props();

  const missing = new SvelteSet<HTMLImageElement>();
  async function failed({ target }: Event) {
    if (!(target instanceof HTMLImageElement)) return;
    const path = target.getAttribute('src');
    if (!path?.startsWith('/api/v1/images/')) return;
    const offline = !navigator.onLine;
    const discarded = await discardDamagedImage(path);
    if (!el?.contains(target) || target.naturalWidth) return;
    if (discarded) onlost();
    if (offline && navigator.onLine) target.src = path;
    else missing.add(target);
  }

  function retryImages() {
    for (const image of missing) image.src = image.src;
    missing.clear();
  }

  let blocks: Element[] | undefined;
  let spans: Span[] | undefined;
  let rendered = $state(0);
  let painted: Placement[] | undefined;
  let renderedKey = '';
  $effect(() => {
    if (!row || !el) return;
    const key = `${row.document_id}:${row.content_id}`;
    if (key === renderedKey) return;
    renderedKey = key;
    missing.clear();
    el.innerHTML = row.html;
    painted = undefined;
    for (const a of el.querySelectorAll<HTMLAnchorElement>('a[href]')) {
      if (!a.getAttribute('href')!.startsWith('#')) {
        a.target = '_blank';
        a.rel = 'noopener noreferrer';
      }
    }
    blocks = spans = undefined;
    picked = null;
    onrender({ text: el.textContent ?? '', headings: headingsOf(el) });
    untrack(() => (rendered += 1));
  });
  $effect(() => {
    if (!rendered) return;
    // Checking the selection would lay out the new text before its marks are in place.
    if (painted) paintMarks(el!, placements, painted);
    else wrapMarks(el!, placements);
    painted = placements;
  });

  export function topOf(offset: number): number | null {
    return rangeAt(el!, offset)?.getBoundingClientRect().top ?? null;
  }
  export function offsetAt(y: number): number | null {
    const blocks = landmarks();
    const i = lastAbove(blocks, y);
    if (i < 0) return null;
    spans ??= spansOf(el!, blocks);
    return offsetOnLine(blocks[i]!, spans[i]!, y);
  }
  export const spanOf = (range: Range): Span | null => spanOfRange(el!, range);
  export const ready = async (): Promise<void> => {};
  export const tops = (): Map<string, number | null> =>
    new Map(Array.from(el!.querySelectorAll<HTMLElement>('mark[data-hid][tabindex="0"]'), (m) => [m.dataset.hid!, m.getBoundingClientRect().top]));
  export const landmarks = (): Element[] => (blocks ??= blocksOf(el!));

  /** The paragraph under the mouse, or the one the arrow keys went to. */
  let picked: Element | null = null;
  export function pick(block: Element | null, by: 'mouse' | 'key' = 'mouse') {
    if (block === picked && by === 'mouse') return;
    picked?.removeAttribute('data-focused-block');
    picked = block;
    block?.setAttribute('data-focused-block', by);
  }
  export function pickedPart(): { span: Span; rect: DOMRect } | null {
    const span = picked && blockSpan(el!, picked);
    return span ? { span, rect: picked!.getBoundingClientRect() } : null;
  }
  /** To the paragraph below or above. One that is higher than the screen is read to its end first. */
  export function step(delta: 1 | -1) {
    const box = picked?.getBoundingClientRect();
    const page = innerHeight * 0.6;
    if (box && box.height > page && (delta > 0 ? box.bottom > innerHeight : box.top < 0)) return scrollBy(0, delta * page);
    const blocks = landmarks();
    const next = blocks[picked ? blocks.indexOf(picked) + delta : 0] as HTMLElement | undefined;
    if (!next) return scrollBy(0, delta * page);
    pick(next, 'key');
    next.tabIndex = -1;
    next.focus({ preventScroll: true });
    next.scrollIntoView({ block: next.getBoundingClientRect().height > page ? 'start' : 'center', behavior: 'auto' });
  }
  function onpointerover(e: PointerEvent) {
    if (e.pointerType === 'mouse') pick(blockOf(el!, e.target as Node));
  }
</script>

<svelte:window ononline={retryImages} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="prose body" {hidden} bind:this={el} {onpointerover} onerrorcapture={failed}></div>
{#if missing.size && !hidden}
  <p class="hint" role="status">
    {missing.size === 1 ? 'One image couldn’t load.' : 'Some images couldn’t load.'}
    <button type="button" class="btn small" onclick={retryImages}>Retry images</button>
  </p>
{/if}

<style>
  .body[hidden] { display: none; }
  .body :global([data-focused-block]:focus) { outline: none; }
</style>
