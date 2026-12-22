<script lang="ts">
  let { size = 26 }: { size?: number } = $props();
</script>

<svg viewBox="0 0 64 64" width={size} height={size} aria-hidden="true" focusable="false">
  <path d="M10 15H54A22 22 0 0 1 10 15Z" fill="currentColor" />
  <path d="M24 44v11" stroke="currentColor" stroke-width="5.5" stroke-linecap="round" />
  <path d="M40 44v11" stroke="var(--ink-yellow-solid)" stroke-width="5.5" stroke-linecap="round" />
</svg>
