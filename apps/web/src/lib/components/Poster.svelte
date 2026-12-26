<script lang="ts">
  import type { Item } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  import DotIcon from './DotIcon.svelte';
  import { cardLabels } from '../core/card-labels';
  let { item, heading, lazy = false, wide = false, landscape = false, detail = false }: {
    item: Item; heading?: string; lazy?: boolean; wide?: boolean; landscape?: boolean; detail?: boolean;
  } = $props();
</script>

{#snippet cover()}
  <span class="cover">
    {#if detail}
      <DotIcon name={item.kind === 'Collection' ? 'libraries' : 'film'} tone="#9599a2" />
    {:else if !wide}
      <span class="art-title" aria-hidden="true">{heading ?? cardLabels(item).heading}</span>
    {/if}
  </span>
{/snippet}

<div class="poster" class:wide class:landscape>
  <div class="art">
    {#if item.artwork}
      <RemoteImage art={item.artwork} {lazy}>{@render cover()}</RemoteImage>
    {:else}
      {@render cover()}
    {/if}
    {#if item.watched === true}<span class="watched" title="Watched"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4L19 6" /></svg><span class="watched-label">Watched</span></span>{/if}
  </div>
  {#if !wide && item.progress}<span class="progress level"><span style={`width: ${item.progress}%`}></span></span>{/if}
</div>

<style>
  .poster { position: relative; }
  .art { position: relative; aspect-ratio: 2 / 3; overflow: hidden; border-radius: .625rem; background: var(--surface); container-type: inline-size; }
  .art::after { content: ''; position: absolute; inset: 0; border-radius: inherit; box-shadow: inset 0 0 0 1px #ffffff14; pointer-events: none; }
  .landscape .art { aspect-ratio: 16 / 9; }
  .wide, .wide .art { height: 100%; }
  .wide .art { border-radius: 0; }
  .cover {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    place-items: center;
    padding: 10%;
    background: linear-gradient(var(--raised), transparent 30% 70%, var(--raised)), var(--unlit), var(--raised);
  }
  .art-title {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    overflow: hidden;
    overflow-wrap: anywhere;
    text-align: center;
    text-wrap: balance;
    text-shadow: 0 0 6px var(--raised), 0 0 6px var(--raised);
    font-size: clamp(1rem, 10cqw, 1.5rem);
    font-weight: 500;
    line-height: 1.3;
    color: var(--soft);
  }
  .landscape .art-title { -webkit-line-clamp: 2; line-clamp: 2; font-size: 1.125rem; }
  .watched { position: absolute; top: 8px; right: 8px; display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: #000d; color: var(--system); pointer-events: none; }
  .watched svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2.5; stroke-linecap: round; stroke-linejoin: round; }
  .watched-label { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .progress { --pitch: 4px; position: absolute; inset: calc(100% + 4px) 0 auto; }
</style>
