<script lang="ts">
  import { shells } from '../../lib/showcase';
</script>

<svelte:head>
  <title>Showcase · Screenroom</title>
  <meta name="description" content="Earlier Screenroom app screenshots and selected Jellyfin playback tests for web, mobile, desktop, and TV." />
</svelte:head>

<header class="page-intro">
  <h1>App showcase</h1>
  <p class="lead">See earlier versions of the Screenroom apps. Library and search screenshots use an example catalog. Playback screenshots come from separate Jellyfin tests.</p>
</header>

<ul class="app-grid" aria-label="Apps">
  {#each shells as shell}
    <li>
      <a class="app-link" href={`/showcase/${shell.slug}/`}>
        <img src={shell.flows[0].screenshots[0].src} alt="" loading="lazy" />
        <span>{shell.name}</span>
      </a>
      <p>{shell.description}</p>
    </li>
  {/each}
</ul>

<style>
  .app-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); gap: var(--space-4); margin: 0; padding: 0; list-style: none; }
  .app-link { display: block; font-size: 1.125rem; font-weight: 600; }
  .app-link img { display: block; width: 100%; aspect-ratio: 16 / 10; object-fit: contain; background: var(--surface-inset); margin-bottom: var(--space-1); }
  li p { margin: 0; color: var(--text-secondary); font-size: var(--text-small); }
</style>
