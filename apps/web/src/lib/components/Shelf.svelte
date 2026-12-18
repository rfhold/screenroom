<script lang="ts">
  import type { Item } from '../core/models';
  import { itemHref, type Location } from '../core/navigation';
  import Icon from './Icon.svelte';
  import PosterCard from './PosterCard.svelte';

  let { row, location, refresh }: {
    row: { id: string; title: string; items: Item[]; readError: string };
    location: Location;
    refresh: () => void;
  } = $props();
  const id = $props.id();
  const wide = $derived(row.id === 'continue-watching');
  const grid = $derived(row.id === 'catalog');
  let shelf = $state<HTMLDivElement>();
  let previous = $state(false);
  let next = $state(false);
  function measure() {
    if (!shelf || grid) return;
    previous = shelf.scrollLeft > 1;
    next = shelf.scrollLeft + shelf.clientWidth < shelf.scrollWidth - 1;
  }
  $effect(() => {
    if (!shelf || grid) return;
    const observer = new ResizeObserver(measure);
    observer.observe(shelf);
    return () => observer.disconnect();
  });
  function move(direction: number) {
    if (!shelf || !shelf.firstElementChild) return;
    const step = shelf.firstElementChild.getBoundingClientRect().width + parseFloat(getComputedStyle(shelf).columnGap);
    const count = Math.max(1, Math.floor(shelf.clientWidth / step));
    shelf.scrollBy({ left: direction * count * step, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
  }
</script>

<section aria-labelledby={id} data-view={row.id}>
  <header>
    <h2 {id}>{row.title}</h2>
    {#if previous || next}
      <div class="steps" data-scroll-buttons>
        <button class="icon-button" aria-label={`Previous titles in ${row.title}`} aria-disabled={!previous} onclick={() => move(-1)}><Icon name="left" size={18} /></button>
        <button class="icon-button" aria-label={`More titles in ${row.title}`} aria-disabled={!next} onclick={() => move(1)}><Icon name="right" size={18} /></button>
      </div>
    {/if}
  </header>
  {#if row.readError}
    <div class="row-error"><p role="alert">{row.readError}</p><button onclick={refresh}>Retry</button></div>
  {/if}
  {#if row.items.length}
    <div bind:this={shelf} class:grid class:poster-row={!grid} class:wide onscroll={measure}>
      {#each row.items as item (item.id)}<PosterCard {item} {wide} href={itemHref(location, item)} />{/each}
    </div>
  {/if}
</section>

<style>
  section { min-width: 0; container-type: inline-size; }
  header, .steps, .row-error { display: flex; align-items: center; }
  header { gap: .75rem; justify-content: space-between; min-height: 44px; margin-bottom: .875rem; }
  h2 { margin: 0; }
  .steps { gap: .5rem; }
  .steps button[aria-disabled='true'] { opacity: .45; cursor: default; }
  .row-error { flex-wrap: wrap; gap: 1rem; color: var(--muted); }
  .row-error p { margin: 0; }
  .poster-row {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: clamp(8.75rem, 35cqw, 11rem);
    gap: var(--gap);
    overflow-x: auto;
    padding: .5rem var(--gutter);
    margin: -.5rem calc(-1 * var(--gutter));
    scroll-padding-inline: var(--gutter);
    scroll-snap-type: x proximity;
    overscroll-behavior-x: contain;
    scrollbar-width: none;
  }
  .poster-row :global(.card) { scroll-snap-align: start; }
  .wide { grid-auto-columns: min(22rem, 85cqw); }
  @media (pointer: coarse) {
    .steps { display: none; }
    header { margin-bottom: .75rem; min-height: 2rem; }
  }
</style>
