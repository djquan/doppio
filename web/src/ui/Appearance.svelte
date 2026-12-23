<script lang="ts">
  import { fromStore } from 'svelte/store';
  import { layout } from '../app/layout.svelte.ts';
  import { reading, setReading, SIZES, THEMES, WIDTHS } from '../app/prefs.ts';
  import Choices from './Choices.svelte';
  import Popup from './Popup.svelte';

  let { from, onclose }: { from: DOMRect; onclose: () => void } = $props();
  const prefs = fromStore(reading);
</script>

<Popup label="Appearance" {from} width={336} clear {onclose}>
  <div class="all">
    <p>Text size</p>
    <Choices joined label="Text size" options={SIZES} value={prefs.current.size} onpick={(size) => setReading({ size })} />
    {#if layout.nav !== 'tabs'}
      <p>Line length</p>
      <Choices joined label="Line length" options={WIDTHS} value={prefs.current.width} onpick={(width) => setReading({ width })} />
    {/if}
    <p>Theme</p>
    <Choices joined label="Theme" options={THEMES} value={prefs.current.theme} onpick={(theme) => setReading({ theme })} />
  </div>
</Popup>

<style>
  .all { display: grid; gap: 0.4rem; padding: 0.4rem 0.6rem 0.8rem; }
  p { font-size: 0.9rem; font-weight: 560; color: var(--steel); margin-top: 0.5rem; }
</style>
