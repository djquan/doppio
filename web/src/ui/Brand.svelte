<script lang="ts">
  let { size = 26 }: { size?: number } = $props();
</script>

<svg viewBox="0 0 64 64" width={size} height={size} aria-hidden="true" focusable="false">
  <path d="M9 13H55A23 23 0 0 1 9 13Z" fill="currentColor" />
  <path d="M21.5 32h9l-2.4 11h-4.2Z" fill="currentColor" />
  <path d="M33.5 32h9l-2.4 11h-4.2Z" fill="var(--ink-yellow-solid)" />
  <path d="M26 47v10" stroke="currentColor" stroke-width="4" stroke-linecap="round" />
  <path d="M38 47v10" stroke="var(--ink-yellow-solid)" stroke-width="4" stroke-linecap="round" />
</svg>
