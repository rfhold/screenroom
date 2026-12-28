<script lang="ts">
  import Poster from './Poster.svelte';
  import type { Item } from '../core/models';
  import { cardLabels } from '../core/card-labels';
  let { item, href, selected = false, seasonContext = false, onSelect }: {
    item: Item; href: string; selected?: boolean; seasonContext?: boolean; onSelect?: () => void;
  } = $props();
  function select(event: MouseEvent) {
    if (!onSelect || event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    onSelect();
  }
  const labels = $derived(cardLabels(item, seasonContext));
  const subtitle = $derived(item.kind === 'Movie' && !item.year ? '' : labels.subtitle);
  const description = $derived([
    labels.heading, item.kind, item.kind === 'Episode' ? subtitle : item.meta || item.year,
    item.watched == null ? '' : item.watched ? 'Watched' : 'Unwatched', item.progress && `Playback progress ${item.progress}%`,
    selected && onSelect && 'Select again to show season details'
  ].filter(Boolean).join(' · '));
</script>

<a class="card" class:episode={seasonContext} {href} onclick={select} aria-current={selected ? 'page' : undefined}
  aria-label={description} title={description}>
  <Poster {item} heading={labels.heading} landscape={seasonContext} lazy />
  <span class="caption">
    <span class="title">{#if labels.number}{#if labels.primary}<span class="series-name">{labels.primary}</span>{/if}<span class="episode-number">{labels.number}</span>{:else}{labels.primary}{/if}</span>
    {#if subtitle}<span class="metadata">{subtitle}</span>{/if}
  </span>
</a>

<style>
  .card { display: block; text-decoration: none; min-width: 0; border-radius: .625rem; color: inherit; scroll-margin-block: 4.5rem .5rem; }
  .card:hover :global(.art) { filter: brightness(1.12); }
  .card[aria-current] :global(.art) { outline: 2px solid var(--system); outline-offset: 3px; }
  .card:focus-visible { outline: none; }
  .card:focus-visible :global(.art) { outline: 2px solid var(--you); outline-offset: 3px; }
  .caption { display: block; margin-top: .625rem; padding: .375rem .5rem .5rem .125rem; border-radius: .5rem; }
  .card:focus-visible .caption { text-shadow: var(--halo); background: linear-gradient(90deg, transparent, var(--background) 85%), var(--dots); }
  .title, .metadata { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; line-height: 1.35; }
  .title { font-weight: 600; font-size: 14px; }
  .episode-number { color: var(--muted); font-size: 12px; font-weight: 400; }
  .series-name { margin-right: .375rem; }
  .series-name + .episode-number { display: inline-block; }
  .metadata { color: var(--muted); font-size: .875rem; margin-top: .125rem; }
  .card:focus-visible :is(.metadata, .episode-number) { color: var(--soft); }
  .episode .metadata { color: var(--text); font-size: 1rem; font-weight: 500; }
  .episode .episode-number { font-weight: 500; font-size: .875rem; }
  @media (min-width: 44rem) {
    .title { font-size: 1rem; }
    .episode-number { font-size: .875rem; }
  }
</style>
