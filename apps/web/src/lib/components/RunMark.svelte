<script lang="ts">
  import type { SyncResult } from '../core/sync';
  import Activity from './Activity.svelte';
  /** A result as a coloured dot shape: block, half block, cross or bar. */
  let { result }: { result: SyncResult } = $props();
  const shapes = {
    succeeded: ['11111', '11111', '11111', '11111', '11111'],
    partial: ['00001', '00011', '00111', '01111', '11111'],
    failed: ['10001', '01010', '00100', '01010', '10001'],
    cancelled: ['00000', '00000', '11111', '00000', '00000']
  };
</script>

{#if result === 'running'}<Activity />
{:else}
  <svg class={result} viewBox="0 0 5 5" aria-hidden="true">
    {#each shapes[result] ?? shapes.cancelled as row, y}{#each row as dot, x}<circle cx={x + .5} cy={y + .5} r={dot === '1' ? .38 : .16} opacity={dot === '1' ? 1 : .4} />{/each}{/each}
  </svg>
{/if}

<style>
  svg { width: 1.375rem; height: 1.375rem; flex: none; fill: currentColor; }
  .succeeded { color: var(--system); }
  .partial { color: var(--partial); }
  .failed { color: var(--problem); }
  .cancelled { color: var(--muted); }
</style>
