<script lang="ts">
  import Poster from './Poster.svelte';
  import type { Item } from '../core/models';
  import { cardLabels } from '../core/card-labels';
  import { coverColor } from '../core/cover';
  let { item, href, seasonContext = false, wide = false }: { item: Item; href: string; seasonContext?: boolean; wide?: boolean } = $props();
  const labels = $derived(cardLabels(item, seasonContext));
  const subtitle = $derived(item.kind === 'Movie' && !item.year ? '' : labels.subtitle);
  const description = $derived([
    labels.heading, item.kind, item.kind === 'Episode' ? subtitle : item.meta || item.year,
    item.watched === true && 'Watched', item.progress && `Playback progress ${item.progress}%`
  ].filter(Boolean).join(' · '));
</script>

<a class="card" class:wide class:episode={seasonContext} {href} aria-label={description} title={description} style:--tone={wide ? coverColor(item.id) : undefined}>
  <Poster {item} heading={labels.heading} {wide} landscape={seasonContext} lazy />
  <span class="caption">
    <span class="title">{#if labels.number}{#if labels.primary}<span class="series-name">{labels.primary}</span>{/if}<span class="episode-number">{labels.number}</span>{:else}{labels.primary}{/if}</span>
    {#if subtitle}<span class="metadata">{subtitle}</span>{/if}
    {#if wide && item.progress}
      <span class="completion">{item.progress}% complete</span>
      <span class="bar"><span style:width={`${item.progress}%`}></span></span>
    {/if}
  </span>
</a>

<style>
  .card { display: block; text-decoration: none; min-width: 0; border-radius: .75rem; color: inherit; }
  .card:hover :global(.poster) { filter: brightness(1.12); }
  .caption { display: block; margin-top: .625rem; }
  .title, .metadata { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; line-height: 1.35; }
  .title { font-weight: 600; font-size: 14px; }
  .episode-number { color: var(--muted); font-size: 12px; font-weight: 400; }
  .series-name + .episode-number { display: inline-block; margin-left: .375rem; }
  .metadata, .completion { color: var(--muted); font-size: .875rem; margin-top: .25rem; }
  .episode .metadata { color: var(--text); font-size: 1rem; font-weight: 600; }
  .episode .episode-number { font-weight: 600; font-size: .875rem; color: var(--accent); }
  .wide {
    position: relative;
    display: flex;
    align-items: stretch;
    isolation: isolate;
    overflow: hidden;
    min-height: 11.5rem;
    background-color: var(--raised);
    background-image: linear-gradient(110deg, color-mix(in srgb, var(--tone) 20%, var(--surface)), transparent);
  }
  .wide :global(.poster) {
    position: absolute;
    z-index: -1;
    right: 0;
    top: 0;
    width: 42%;
    mask-image: linear-gradient(90deg, transparent, black 35%);
  }
  .wide .caption { width: 63%; display: flex; flex-direction: column; padding: 1.25rem; margin: 0; }
  .wide .title { font-size: 1.125rem; line-height: 1.2; letter-spacing: -.015em; -webkit-line-clamp: 3; line-clamp: 3; }
  .completion { margin-top: auto; padding-top: 1rem; color: var(--text); font-size: .8125rem; font-variant-numeric: tabular-nums; }
  .bar { margin-top: .5rem; background: #0008; border-radius: 1rem; height: 5px; }
  .bar span { display: block; height: 100%; border-radius: inherit; background: var(--accent); }
  @media (min-width: 44rem) {
    .title { font-size: 1rem; }
    .episode-number { font-size: .875rem; }
    .wide .title { font-size: 1.25rem; }
  }
  @media (max-width: 44rem) {
    .wide { min-height: 10rem; }
    .wide .caption { padding: 1rem; }
  }
  @media (forced-colors: active) { .bar span { background: Highlight; } }
</style>
