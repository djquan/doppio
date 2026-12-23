<script lang="ts" generics="T extends string">
  interface Props {
    label: string;
    options: readonly (readonly [T, string])[];
    value: T;
    onpick: (value: T) => void;
    /** All in one row of equal parts. */
    joined?: boolean;
  }
  let { label, options, value, onpick, joined = false }: Props = $props();
</script>

<div class={['choices', joined && 'joined']} role="radiogroup" aria-label={label}>
  {#each options as [v, name] (v)}
    <button type="button" role="radio" aria-checked={value === v} onclick={() => onpick(v)}>{name}</button>
  {/each}
</div>

<style>
  .choices { display: flex; flex-wrap: wrap; gap: 0.4rem; }
  button { min-height: 2.75rem; padding: 0 1rem; border: 1px solid var(--rule); border-radius: 0.5rem; background: var(--raise); font-weight: 560; }
  button:hover { border-color: var(--steel); }
  button[aria-checked='true'] { background: var(--enamel); color: var(--on-enamel); border-color: var(--enamel); }
  .joined { display: grid; grid-auto-flow: column; grid-auto-columns: 1fr; gap: 0; max-width: 26rem; }
  .joined button { padding: 0 0.3rem; font-size: 0.9rem; border-radius: 0; margin-left: -1px; }
  .joined button:first-child { border-radius: 0.5rem 0 0 0.5rem; margin-left: 0; }
  .joined button:last-child { border-radius: 0 0.5rem 0.5rem 0; }
</style>
