<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { acquireArtwork } from '../core/client';
  import type { Artwork } from '../core/models';
  let { art, lazy = false, children }: { art: Artwork; lazy?: boolean; children?: Snippet } = $props();
  const artworkUrl = $derived(art.url);
  let frame: HTMLSpanElement;
  let visible = $state(false);
  let source = $state('');
  let missing = $state(false);
  onMount(() => {
    if (!lazy || typeof IntersectionObserver === 'undefined') {
      visible = true;
      return;
    }
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      visible = true;
      observer.disconnect();
    }, { rootMargin: '480px 320px', scrollMargin: '0px 320px' });
    observer.observe(frame);
    return () => observer.disconnect();
  });
  $effect(() => {
    if (!visible) return;
    source = ''; missing = false;
    let active = true;
    const image = acquireArtwork(artworkUrl);
    image.loaded.then(url => { if (active) source = url; }, () => { if (active) missing = true; });
    return () => { active = false; image.release(); };
  });
</script>
<span bind:this={frame} class="frame">
  {#if source}
    <img src={source} alt={art.label} decoding="async" onerror={() => { missing = true; source = ''; }} />
  {:else}
    <span class:image-state={visible} role={art.label ? 'img' : undefined} aria-hidden={!art.label}
      aria-label={art.label ? (missing ? `${art.label}: artwork unavailable` : art.label) : undefined}>
      {@render children?.()}
    </span>
  {/if}
</span>
<style>
  img, span { display: block; width: 100%; height: 100%; object-fit: cover; border-radius: inherit; }
</style>
