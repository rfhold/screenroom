<script lang="ts">
  import type { Item } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  import Icon from './Icon.svelte';
  import { cardLabels } from '../core/card-labels';
  import { coverColor } from '../core/cover';
  let { item, heading, lazy = false, wide = false, landscape = false, detail = false }: {
    item: Item; heading?: string; lazy?: boolean; wide?: boolean; landscape?: boolean; detail?: boolean;
  } = $props();
</script>

{#snippet cover()}
  <span class="cover">
    {#if detail}
      <Icon name={item.kind === 'Collection' ? 'libraries' : 'film'} size={40} />
    {:else if !wide}
      <span class="art-title" aria-hidden="true">{heading ?? cardLabels(item).heading}</span>
    {/if}
  </span>
{/snippet}

<div class="poster" class:wide class:landscape style:--tone={coverColor(item.id)}>
  {#if item.artwork}
    <RemoteImage art={item.artwork} {lazy}>{@render cover()}</RemoteImage>
  {:else}
    {@render cover()}
  {/if}
  {#if item.watched === true}<span class="watched" title="Watched"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4L19 6" /></svg><span class="watched-label">Watched</span></span>{/if}
  {#if !wide && item.progress}<span class="progress"><span style={`width: ${item.progress}%`}></span></span>{/if}
</div>

<style>
  .poster { aspect-ratio: 2 / 3; position: relative; overflow: hidden; border-radius: .75rem; background: var(--surface); container-type: inline-size; }
  .poster::after { content: ''; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px #ffffff14; pointer-events: none; }
  .landscape { aspect-ratio: 16 / 9; }
  .wide { border-radius: 0; height: 100%; }
  .wide::after { display: none; }
  .cover {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 10%;
    background: linear-gradient(160deg, #090c1266, #0c0d11dd 85%), var(--tone);
  }
  .cover::before {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(135deg, transparent 15%, #ffffff0d 15% 26%, transparent 26% 31%, #ffffff0d 31% 42%, transparent 42%);
  }
  .cover :global(svg) { color: var(--cream); width: 36cqw; height: auto; opacity: .8; }
  .art-title {
    position: relative;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    overflow: hidden;
    overflow-wrap: anywhere;
    text-align: center;
    text-wrap: balance;
    font-size: clamp(1rem, 11cqw, 1.75rem);
    font-weight: 700;
    line-height: 1.2;
    letter-spacing: -.025em;
    color: #fff;
  }
  .landscape .art-title { -webkit-line-clamp: 2; line-clamp: 2; font-size: 1.125rem; }
  .watched { position: absolute; top: 8px; right: 8px; display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: #101113eb; color: var(--cream); pointer-events: none; }
  .watched svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2.5; stroke-linecap: round; stroke-linejoin: round; }
  .watched-label { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .progress { position: absolute; inset: auto 0 0; height: 5px; background: #101113dc; box-shadow: 0 -1px 4px #0006; }
  .progress span { display: block; height: 100%; background: var(--accent); }
  @media (forced-colors: active) { .progress span { background: Highlight; } }
</style>
