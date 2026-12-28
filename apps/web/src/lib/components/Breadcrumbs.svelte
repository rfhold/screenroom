<script lang="ts">
  import { href, libraryHref, type Location } from '../core/navigation';
  import Icon from './Icon.svelte';
  let { location, onBack }: { location: Location; onBack: () => void } = $props();
  const browse = $derived({ ...location, screen: 'browse' as const, title: undefined });
  const ancestors = $derived(location.title || location.path.at(-1)?.kind === 'Season' ? location.path : location.path.slice(0, -1));
</script>

<nav aria-label="Breadcrumb">
  <button class="icon-button" aria-label="Back" title="Back" data-entry={location.title?.kind === 'Collection' ? '' : undefined} onclick={onBack}><Icon name="back" /></button>
  <ol>
    <li><a class="dot-focus" href={libraryHref({ id: 'all', title: '' }, location.sourceId)}>Libraries</a></li>
    {#if location.library.id !== 'all' && !location.notFound && (location.path.length || location.title)}
      <li><a class="dot-focus" href={libraryHref(location.library, location.sourceId)}>{location.library.title}</a></li>
    {/if}
    {#each ancestors as item, index}
      <li><a class="dot-focus" href={href(browse, { path: location.path.slice(0, index + 1) })}>{item.title}</a></li>
    {/each}
  </ol>
</nav>

<style>
  nav { display: flex; align-items: start; gap: .5rem; margin: -.5rem 0 .75rem -.75rem; }
  ol { display: flex; white-space: nowrap; overflow-x: auto; scrollbar-width: thin; column-gap: .75rem; padding: .125rem .625rem; margin: 0; list-style: none; font-size: .9375rem; }
  li { display: flex; align-items: center; gap: .75rem; flex: none; }
  li + li::before { content: ''; width: 5px; height: 5px; border-top: 1px solid var(--muted); border-right: 1px solid var(--muted); transform: rotate(45deg); align-self: center; flex: none; margin-right: 2px; }
  a { color: var(--muted); text-decoration: none; display: flex; align-items: center; min-height: 44px; }
  a { padding-inline: .5rem; margin-inline: -.5rem; border-radius: .5rem; }
  a:hover { color: var(--text); text-decoration: underline; }
  @media (max-width: 44rem) {
    nav { margin-bottom: 1rem; }
    ol { column-gap: .5rem; font-size: .875rem; }
    li { gap: .5rem; }
    li:first-child:not(:last-child) { display: none; }
    li:nth-child(2)::before { display: none; }
  }
</style>
