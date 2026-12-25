<script lang="ts" generics="T extends string">
  interface Props {
    label: string;
    options: readonly (readonly [T, string])[];
    value: T;
    onpick: (value: T) => void;
    /** Equal parts that share their borders when there is room for one row. */
    joined?: boolean;
  }
  let { label, options, value, onpick, joined = false }: Props = $props();
  const group = $props.id();
</script>

<div class={['choices', joined && 'joined']} role="radiogroup" aria-label={label}>
  {#each options as [v, name] (v)}
    <label><input type="radio" name={group} checked={value === v} onchange={() => onpick(v)} />{name}</label>
  {/each}
</div>

<style>
  .choices { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  label { position: relative; display: grid; place-items: center; text-align: center; min-height: 2.75rem; padding: 0 1rem; border: 1px solid var(--rule); border-radius: 0.5rem; background: var(--raise); font-weight: 560; user-select: none; -webkit-user-select: none; }
  label:hover { border-color: var(--steel); }
  label:has(:checked) { background: var(--enamel); color: var(--on-enamel); border-color: var(--enamel); }
  label:has(:focus-visible) { z-index: 1; outline: 2px solid var(--focus); outline-offset: 2px; }
  /* All of the choice is the button, which has no look of its own. */
  input { appearance: none; position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; outline: none; cursor: pointer; -webkit-tap-highlight-color: transparent; }
  .joined { container: choices / inline-size; display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 0; max-width: 26rem; }
  .joined label { padding: 0 0.3rem; font-size: 0.9rem; }
  @container choices (width > 17rem) {
    .joined label { border-radius: 0; margin-left: -1px; }
    .joined label:first-child { border-radius: 0.5rem 0 0 0.5rem; margin-left: 0; }
    .joined label:last-child { border-radius: 0 0.5rem 0.5rem 0; }
  }
  @container choices (max-width: 17rem) {
    .joined label { margin: 0.1rem; }
    .joined label:nth-child(odd) { grid-column: 1; }
    .joined label:nth-child(even) { grid-column: 2; }
    .joined label:last-child:nth-child(odd) { grid-column: 1 / 3; }
  }
</style>
