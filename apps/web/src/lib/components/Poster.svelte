<script lang="ts">
  import type { Item } from '../core/models';
  import RemoteImage from './RemoteImage.svelte';
  import { cardLabels } from '../core/card-labels';
  let { item, heading }: { item: Item; heading?: string } = $props();
</script>

<div class="poster">
  {#if item.artwork}<RemoteImage art={item.artwork} />{:else}
  <span class="art-title" aria-hidden="true">{heading ?? cardLabels(item).heading}</span>
  {/if}
  {#if item.watched === true}<span class="watched" title="Watched"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m5 12 4 4L19 6" /></svg><span class="watched-label">Watched</span></span>{/if}
  {#if item.progress}<span class="progress"><span style={`width: ${item.progress}%`}></span></span>{/if}
</div>

<style>
  .poster { aspect-ratio: 2 / 3; position: relative; overflow: hidden; border-radius: 10px; background: var(--surface); box-shadow: inset 0 0 0 1px var(--border); }
  .art-title { position: absolute; inset: 0; display: grid; place-content: center; padding-inline: 12px; overflow-wrap: anywhere; text-align: center; font-size: 16px; line-height: 1.35; color: var(--muted); }
  .watched { position: absolute; top: 8px; right: 8px; display: grid; place-items: center; width: 26px; height: 26px; border-radius: 50%; background: #171717ee; color: var(--text); pointer-events: none; }
  .watched svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 2.5; stroke-linecap: round; stroke-linejoin: round; }
  .watched-label { position: absolute; width: 1px; height: 1px; padding: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .progress { position: absolute; inset: auto 0 0; height: 4px; background: #ffffff35; }
  .progress span { display: block; height: 100%; background: #e9e9e9; }
</style>
