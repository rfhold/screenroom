<script lang="ts">
  import { tick } from 'svelte';
  import { focusControl } from '../core/remote';

  let { more, loading, error = '', load }: { more: boolean; loading: boolean; error?: string; load: () => void } = $props();
  let sentinel: HTMLDivElement;
  let automatic = $state(0);
  let pending = $state(false);
  async function request() {
    if (pending || loading || !more) return;
    const grid = sentinel.previousElementSibling;
    const start = grid?.childElementCount ?? 0;
    pending = true;
    try {
      await load();
      await tick();
      if (!sentinel?.contains(document.activeElement)) return;
      const next = grid?.children.item(start);
      if (next instanceof HTMLElement) focusControl(next);
    } finally { pending = false; }
  }
  $effect(() => {
    if (!more || loading || error || automatic >= 2 || !sentinel || typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(entries => { if (entries.some(entry => entry.isIntersecting)) { automatic++; void request(); } });
    observer.observe(sentinel);
    return () => observer.disconnect();
  });
</script>
<svelte:window onscroll={() => automatic = 0} />
<div bind:this={sentinel} class="pagination">
  {#if error}<p role="alert">{error}</p>{/if}
  {#if more || pending}<button aria-disabled={loading} onclick={request}>{loading ? 'Loading…' : error ? 'Retry' : 'Load more'}</button>{/if}
</div>
<style>.pagination { margin: 1.5rem 0; }</style>
