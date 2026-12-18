<script lang="ts">
  import Poster from './Poster.svelte';
  import People from './People.svelte';
  import Icon from './Icon.svelte';
  import { coverColor } from '../core/cover';
  import type { Item } from '../core/models';
  import type { SourceLibraryScope } from '../../../../../target/client-core/wasm/screenroom_client_core';
  let { item, onPlay }: { item: Item; context?: SourceLibraryScope; onPlay?: (fromStart?: boolean) => void } = $props();
  const resume = $derived(!!item.progress && item.progress < 100);
  const parent = $derived(item.kind === 'Season' || item.kind === 'Series');
  const metadata = $derived([...new Set([
    item.kind === 'Season' ? '' : item.kind, item.year || '', item.runtime, ...item.meta.split(' · '),
    item.kind === 'Episode' && item.releaseDate ? `Aired ${item.releaseDate}` : ''
  ].filter(Boolean).map(String))].join(' · '));
  function referenceStatus(status: string) {
    switch (status.trim().toLowerCase()) {
      case 'source_supplied': return 'Jellyfin supplied this catalog reference.';
      case 'verified': return 'Verified catalog reference.';
      case 'matched': return 'Matched catalog reference.';
      case 'available': return 'Catalog listing available.';
      case 'unavailable': return 'Catalog listing unavailable.';
      case 'unverified': return 'Catalog reference not verified.';
      case '': return '';
      default: return 'Catalog status unknown.';
    }
  }
  const score = $derived(item.rating ? item.rating.count === 0 ? 'Unrated' : `${item.rating.value.toFixed(1)}/${item.rating.scale}` : '—');
</script>

<article class="detail" aria-label={`${item.title} details`}>
  <div class="detail-header" class:parent class:plain={parent && !item.artwork} style:--tone={coverColor(item.id)}>
    {#if !parent || item.artwork}<div class="art"><Poster {item} detail /></div>{/if}
    <div class="identity">
      <h1>{item.title}</h1>
      {#if metadata}<p class="muted">{metadata}</p>{/if}
    </div>
    {#if item.kind === 'Movie' || item.kind === 'Episode'}
      <div class="actions">
        <button data-entry data-action="play" class="primary" onclick={() => onPlay?.()}><Icon name="play" size={20}/>{resume ? 'Resume' : 'Play'}</button>
        {#if resume}
          <button data-action="beginning" onclick={() => onPlay?.(true)}>Start over</button>
          <span>{item.progress}% complete</span>
        {/if}
      </div>
    {/if}
    {#if item.overview}<p class="synopsis">{item.overview}</p>{/if}
    {#if item.kind === 'Collection'}<p class="muted synopsis">The catalog doesn’t list the titles in this collection.</p>{/if}
    {#if item.providers.length || item.rating}
      {#key item.id}
        <details>
          <summary>{#if item.rating}{item.rating.provider} <strong>{score}</strong> · {/if}Catalog details</summary>
          {#if item.rating}<p>{item.rating.provider} user rating: {item.rating.count === 0 ? 'Unrated' : `${item.rating.value.toFixed(1)} / ${item.rating.scale}`} · {item.rating.count === null ? 'Vote count unavailable' : `${item.rating.count.toLocaleString('en-US')} votes`}.</p>{#if item.rating.retrievedAt}<p>Rating as of {item.rating.retrievedAt.slice(0, 10)}.</p>{/if}{/if}
          {#each item.providers as provider}
            {@const status = referenceStatus(provider.status)}
            {#if provider.url}
              <p><a href={provider.url} target="_blank" rel="noopener noreferrer" aria-label={`View on ${provider.provider} (opens a new tab)`}>{provider.provider}<Icon name="external" size={16}/></a> {status}</p>
            {:else}
              <p>{[provider.provider, status, 'Link unavailable'].filter(Boolean).join(' · ')}</p>
            {/if}
          {/each}
          <p>A catalog listing does not mean this title is available to play.</p>
        </details>
      {/key}
    {/if}
  </div>
  {#if item.cast.length}<People title="Cast" people={item.cast} />{/if}
  {#if item.crew.length}<People title="Crew" people={item.crew} />{/if}
</article>

<style>
  .detail { container-type: inline-size; }
  .detail-header {
    position: relative; display: grid; align-items: center;
    grid-template-columns: 32% minmax(0, 1fr); gap: 1.25rem var(--gap);
  }
  .detail-header::before {
    content: ''; position: absolute; inset: 0; z-index: -1;
    background: radial-gradient(ellipse at 10% 40%, color-mix(in srgb, var(--tone) 22%, transparent), transparent 70%);
  }
  .art { align-self: start; box-shadow: 0 12px 32px #0005; border-radius: .75rem; }
  h1 { font-size: clamp(1.5rem, 5.5cqw, 3.75rem); letter-spacing: -.04em; }
  p { margin: 0; }
  .muted { font-size: clamp(.875rem, 2cqw, 1rem); margin-top: .75rem; }
  .actions, .synopsis, details { grid-column: 1 / -1; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: .75rem; }
  .actions button { flex: auto; min-height: 48px; font-size: 1rem; }
  .synopsis { max-width: 68ch; font-size: clamp(1rem, 1.6cqw, 1.125rem); line-height: 1.6; }
  .actions span, details { color: var(--muted); font-size: .9375rem; }
  summary { width: fit-content; min-height: 44px; padding-block: .625rem; }
  summary:hover, strong { color: var(--text); }
  details p { margin: .25rem 0; }
  a { display: inline-flex; align-items: center; gap: .375rem; min-height: 44px; margin-right: .5rem; }
  .parent { gap: .875rem var(--gap); margin-bottom: 2rem; }
  .parent h1 { font-size: clamp(1.5rem, 4cqw, 2.5rem); }
  .parent .synopsis { font-size: 1rem; color: var(--muted); }
  .parent.plain { display: flex; flex-direction: column; align-items: start; }
  .plain::before { background: none; }
  @container (min-width: 40rem) {
    .detail-header { grid-template-columns: min(28%, 20rem) minmax(0, 1fr); column-gap: 4cqw; }
    .art { grid-row: 1 / 5; }
    .identity { padding-top: 1rem; align-self: end; }
    .parent { grid-template-columns: min(20%, 10rem) minmax(0, 1fr); grid-template-rows: min-content min-content min-content; align-content: center; column-gap: 3cqw; }
    .parent .identity { padding-top: 0; align-self: start; }
    .parent .art { grid-row: 1 / 4; }
    .actions, .synopsis, details { grid-column: 2; }
    .actions button { flex: none; padding-inline: 1.75rem; }
    details { align-self: start; }
  }
</style>
