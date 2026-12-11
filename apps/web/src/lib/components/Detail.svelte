<script lang="ts">
  import Poster from './Poster.svelte';
  import People from './People.svelte';
  import type { Item } from '../core/models';
  import type { SourceLibraryScope } from '../../../../../target/client-core/wasm/screenroom_client_core';
  let { item, onPlay }: { item: Item; context?: SourceLibraryScope; onPlay?: () => void } = $props();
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
  <div class="detail-header">
  <div class="art"><Poster {item} /></div>
  <div class="information">
    <h1>{item.title}</h1>
    <p class="muted">{[item.kind, item.year, item.meta, item.kind === 'Episode' && item.releaseDate ? `Aired ${item.releaseDate}` : ''].filter(Boolean).join(' · ')}</p>
    {#if item.providers.length || item.rating}
    <div class="metadata" role="group" aria-label="Rating and catalogs">
      <div class="provider-list">
        {#each item.providers as provider}
          {#if provider.url}
          <a class="provider" href={provider.url} target="_blank" rel="noopener noreferrer" aria-label={`View on ${provider.provider}${item.rating?.provider === provider.provider ? `; user rating ${score}` : ''}`}>
            {provider.provider}{#if item.rating?.provider === provider.provider} <strong>{score}</strong>{/if}
          </a>
          {:else}<span class="provider">{provider.provider}{#if item.rating?.provider === provider.provider} <strong>{score}</strong>{/if}</span>{/if}
        {/each}
        {#if item.rating && !item.providers.some(provider => provider.provider === item.rating?.provider)}<span class="provider">{item.rating.provider} <strong>{score}</strong></span>{/if}
      </div>
      {#key item.id}<details>
        <summary>Rating and catalog details</summary>
        <div class="info-content">
          {#if item.rating}<p>{item.rating.provider} user rating: {item.rating.count === 0 ? 'Unrated' : `${item.rating.value.toFixed(1)} / ${item.rating.scale}`} · {item.rating.count === null ? 'Vote count unavailable' : `${item.rating.count.toLocaleString('en-US')} votes`}.</p>{#if item.rating.retrievedAt}<p>Rating as of {item.rating.retrievedAt.slice(0, 10)}.</p>{/if}{/if}
          {#each item.providers as provider}
            {@const status = referenceStatus(provider.status)}
            <p>{[provider.provider, status, provider.url ? '' : 'Link unavailable'].filter(Boolean).join(' · ')}</p>
          {/each}
          <p>A catalog listing does not mean this title is available to play.</p>
        </div>
      </details>{/key}
    </div>
    {/if}
    {#if item.overview}<p>{item.overview}</p>{/if}
    {#if item.kind === 'Movie' || item.kind === 'Episode'}<button onclick={onPlay}>Play</button>{/if}
  </div>
  </div>
    <People title="Cast" people={item.cast} />
    <People title="Crew" people={item.crew} />
</article>

<style>
  .detail { max-width: 1120px; container-type: inline-size; padding-top: 8px; }
  .detail-header { display: grid; grid-template-columns: 1fr; gap: 20px; align-items: start; }
  .art { width: 160px; }
  .information { min-width: 0; }
  h1 { margin: 8px 0; font-size: 28px; }
  p { font-size: 14px; line-height: 1.6; }
  .muted { color: var(--muted); font-size: 12px; }
  .metadata { margin-block: 12px; }
  .provider-list { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: 16px; }
  .provider { font-size: 13px; overflow-wrap: anywhere; color: var(--muted); }
  a.provider { display: inline-flex; align-items: center; gap: 6px; min-height: 44px; color: var(--focus); }
  .provider strong { font-variant-numeric: tabular-nums; }
  summary { width: fit-content; min-height: 44px; padding-block: 12px; cursor: pointer; color: var(--muted); font-size: 13px; }
  summary:hover { color: var(--text); }
  summary:focus-visible, a.provider:focus-visible { outline: 2px solid var(--focus); outline-offset: 3px; }
  .info-content { color: var(--muted); }
  .info-content p { font-size: 12px; margin: 5px 0; overflow-wrap: anywhere; }
  @container (min-width: 640px) { .detail-header { grid-template-columns: 200px minmax(0, 1fr); gap: 30px; } .art { width: 200px; } h1 { font-size: 30px; } }
</style>
