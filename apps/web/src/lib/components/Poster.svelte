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
    {#if item.watched != null}
      {@const label = item.watched ? 'Watched' : 'Unwatched'}
      <span class="watch-dot" class:watched={item.watched} title={label}><i></i><i></i><i></i><span class="sr-only">{label}</span></span>
    {/if}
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
  .watch-dot { position: absolute; bottom: 8px; right: 8px; display: flex; gap: 4px; padding: 6px 8px; border-radius: 1rem; background: #050608e6; }
  i { width: 8px; height: 8px; border-radius: 50%; border: 1.5px solid var(--you); }
  .watched i { background: var(--you); }
  .watch-dot:not(.watched) i:first-child { border-color: #ff855f; background: #ff855f; }
  .progress { --pitch: 4px; position: absolute; inset: calc(100% + 4px) 0 auto; }
</style>
