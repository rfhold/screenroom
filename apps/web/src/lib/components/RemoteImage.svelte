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
    <span class:image-state={visible} class:pending={visible && !missing} role={art.label ? 'img' : undefined} aria-hidden={!art.label}
      aria-label={art.label ? (missing ? `${art.label}: artwork unavailable` : art.label) : undefined}>
      {@render children?.()}
    </span>
  {/if}
</span>
<style>
  img, span { display: block; width: 100%; height: 100%; object-fit: cover; border-radius: inherit; }
  .pending { position: relative; overflow: hidden; }
  .pending::after { content: ''; position: absolute; inset: 0; background: var(--unlit); }
  @media (prefers-reduced-motion: no-preference) {
    .pending::after { background: linear-gradient(105deg, transparent 38%, var(--system), transparent 62%) 0 0 / 300% 100%; mask: radial-gradient(circle, black 1.3px, transparent 1.8px) 50% / 7px 7px; animation: glint 1.65s linear infinite; }
  }
  @keyframes glint { from { background-position: 100% 0; } to { background-position: 0 0; } }
</style>
