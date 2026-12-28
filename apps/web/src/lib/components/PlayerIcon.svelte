<script lang="ts">
  import Icon from './Icon.svelte';
  type Symbol = 'back' | 'play' | 'pause' | 'rewind' | 'forward' | 'volume' | 'muted' | 'fullscreen' | 'shrink' | 'settings' | 'close' | 'subtitles' | 'search';
  let { name, size = 30 }: { name: Symbol; size?: number } = $props();
</script>

{#if name === 'search' || name === 'back' || name === 'close' || name === 'settings'}
  <Icon name={name === 'settings' ? 'filter' : name} {size} />
{:else}
  <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
    {#if name === 'play'}
      {#each { length: 5 } as _, i}
        {#each { length: 5 - i } as _, j}
          <circle cx={2 + 5 * i} cy={2 + 5 * j + 2.5 * i} r="1.9" stroke="none" fill={i === 4 ? '#ff855f' : 'currentColor'} />
        {/each}
      {/each}
    {:else if name === 'forward' || name === 'rewind'}
      <path transform={name === 'forward' ? 'translate(24 0) scale(-1 1)' : undefined} d="M7 1 4 5h5M4 5a10 10 0 1 1-1.5 10" />
      <path stroke-width="1.7" d="M7 11l2-1v6m4-4a2 2 0 0 1 4 0v2a2 2 0 0 1-4 0Z" />
    {:else if name === 'pause'}
      <path stroke-width="4" d="M7 4v16M17 4v16"/>
    {:else if name === 'volume' || name === 'muted'}
      <path d="M2 9h4l6-5v16l-6-5H2ZM16 9a5 5 0 0 1 0 6M19 5a10 10 0 0 1 0 14" style:display={name === 'muted' ? 'none' : undefined} />
      {#if name === 'muted'}<path d="M2 9h4l6-5v16l-6-5H2ZM16 9l6 6m0-6-6 6"/>{/if}
    {:else if name === 'subtitles'}
      <rect x="2" y="4" width="20" height="16" rx="2"/><path d="M6 12h4m4 0h4M6 16h12"/>
    {:else}
      <path d={name === 'fullscreen' ? 'M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6' : 'M9 3v6H3m12-6v6h6m0 6h-6v6m-6 0v-6H3'} />
    {/if}
  </svg>
{/if}

<style>svg { display: block; flex: none; }</style>
