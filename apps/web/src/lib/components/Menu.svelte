<script lang="ts">
  import { page } from '$app/state';
  import type { Library } from '../core/models';
  import { href, libraryHref, type Location } from '../core/navigation';
  import { defaultMethods } from '../core/search';
  import Icon from './Icon.svelte';
  import PlayerIcon from './PlayerIcon.svelte';
  import JellyfinProfile from './JellyfinProfile.svelte';

  import type { Account } from '../core/account';
  let { location, libraries, expanded = $bindable(false), refresh, admin = true, account }: {
    account?: Account;
    admin?: boolean;
    location: Location;
    libraries: Library[];
    expanded: boolean;
    refresh: () => void;
  } = $props();
  const searchHref = $derived(href(location, { screen: 'search', query: '', mode: 'All', person: undefined, source: 'all', methods: defaultMethods(), types: undefined, title: undefined }));
  const maintenance = $derived(location.screen === 'maintenance');
  const profile = $derived((page.state as { profile?: boolean }).profile);
  const category = (kind: string) => `/libraries?kind=${kind}${location.sourceId ? `&source_id=${encodeURIComponent(location.sourceId)}` : ''}`;
  const destinations = $derived([
    { name: 'home', label: 'Home', href: '/', current: location.screen === 'home' },
    { name: 'search', label: 'Search', href: searchHref, current: location.screen === 'search' },
    { name: 'film', label: 'Movies', href: category('Movie'), current: location.category === 'Movie', extra: true },
    { name: 'shows', label: 'Shows', href: category('Series'), current: location.category === 'Series', extra: true },
    { name: 'collections', label: 'Collections', href: category('Collection'), current: location.category === 'Collection', extra: true },
    { name: 'libraries', label: 'Libraries', href: '/maintenance', current: maintenance || (location.screen === 'browse' && !location.category) },
    { name: 'filter', label: 'Settings', href: '/settings', current: location.screen === 'settings' }
  ] as const);
</script>

<aside class:expanded aria-label="Sidebar" data-rail>
  <div class="brand">
    <PlayerIcon name="play" size={28} />
    <strong>Screenroom</strong>
    <button class="toggle icon-button" aria-label={expanded ? 'Collapse sidebar' : 'Expand sidebar'}
      aria-expanded={expanded} aria-controls="sidebar-content" onclick={() => expanded = !expanded}>
      <Icon name={expanded ? 'close' : 'sidebar'} />
    </button>
  </div>
  <nav aria-label="Main menu">
    <div class="destinations" data-destinations>
      {#each destinations as destination}
        <a class="dot-focus" class:extra={'extra' in destination} href={destination.href} aria-current={destination.current ? 'page' : undefined}>
          <Icon name={destination.name} size={24} /><span>{destination.label}</span>
        </a>
      {/each}
    </div>
    <div id="sidebar-content" hidden={!expanded}>
      {#each destinations as destination}
        {#if 'extra' in destination}
          <a class="mobile dot-focus" href={destination.href} aria-current={destination.current ? 'page' : undefined}>
            <Icon name={destination.name} /><span>{destination.label}</span>
          </a>
        {/if}
      {/each}
      <a class="dot-focus" href={libraryHref({ id: 'all', title: '' }, location.sourceId)}><Icon name="libraries"/>Browse libraries</a>
      {#if libraries.length > 1}
        <h2>My libraries</h2>
        {#each libraries.filter(library => library.id !== 'all') as library (library.id)}
          <a class="dot-focus" href={libraryHref(library, location.sourceId)} aria-label={library.title}
            aria-current={location.screen === 'browse' && location.library.id === library.id ? 'page' : undefined}>
            {library.title}
          </a>
        {/each}
      {/if}
      {#if !maintenance}<button onclick={refresh}><Icon name="refresh" />Refresh</button>{/if}
    </div>
  </nav>
</aside>

{#if admin && profile}<JellyfinProfile open {account} onChanged={refresh} onClose={() => history.back()} />{/if}

<style>
  aside {
    position: sticky;
    background: var(--sidebar);
    top: 0;
    align-self: flex-start;
    width: 6rem;
    flex: none;
    display: flex;
    flex-direction: column;
    height: 100dvh;
    overflow-y: auto;
    scrollbar-width: thin;
    padding: 1.5rem .625rem 1rem;
    border-right: 1px solid var(--border);
  }
  aside.expanded { width: 16.5rem; padding-inline: 1rem; }
  .brand { display: flex; align-items: center; justify-content: center; flex-direction: column; gap: .75rem; }
  .brand strong { display: none; font-size: 1.125rem; letter-spacing: -.035em; }
  .expanded .brand { flex-direction: row; gap: .5rem; }
  .expanded .brand strong { display: block; margin-right: auto; }
  nav { display: flex; flex-direction: column; flex: 1; gap: 1.25rem; margin-top: 1.5rem; }
  .destinations { display: grid; gap: .5rem; }
  nav a, aside button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: .375rem;
    min-height: 44px;
    border: 0;
    padding: .625rem .25rem;
    position: relative;
    color: var(--muted);
    background: transparent;
    line-height: 1.3;
    text-decoration: none;
    border-radius: 8px;
    font-size: .875rem;
    font-weight: 500;
  }
  .destinations > * { flex-direction: column; text-align: center; }
  nav a:hover, aside button:hover:enabled { background: var(--raised); color: var(--text); }
  nav a:focus-visible, aside button:focus-visible { background: linear-gradient(90deg, transparent, var(--raised) 90%), var(--dots), var(--raised); color: var(--text); }
  aside nav a[aria-current]:not(:focus-visible) { background: var(--selection); color: #19160f; font-weight: 700; }
  #sidebar-content { border-top: 1px solid var(--border); padding-top: 1rem; }
  #sidebar-content h2 { margin: .5rem .75rem; color: var(--muted); font-size: .875rem; letter-spacing: 0; }
  #sidebar-content .mobile { display: none; }
  #sidebar-content button { width: 100%; margin-top: .75rem; }
  .expanded nav a, .expanded nav button {
    text-align: left;
    justify-content: flex-start;
    flex-direction: row;
    gap: .875rem;
    padding: .75rem;
    font-size: .9375rem;
  }
  @media (min-width: 64rem) {
    aside { width: 16.5rem; padding-inline: 1rem; }
    .brand { flex-direction: row; gap: .5rem; }
    .brand strong { display: block; margin-right: auto; }
    aside nav a, aside nav button, .expanded nav a, .expanded nav button {
      flex-direction: row; justify-content: flex-start; text-align: left; gap: .875rem;
      font-size: 1rem; font-weight: 650; padding: .625rem .875rem; min-height: var(--button-height);
    }
    .destinations a:is(:nth-child(3), :last-child) { margin-top: 1.5rem; }
    .destinations a:is(:nth-child(3), :last-child)::before { content: ''; position: absolute; inset: -1rem 0 auto; border-top: 1px solid var(--border); }
    .destinations a[aria-current]::after { content: ''; width: 8px; height: 8px; background: #bf522d; border-radius: 50%; margin-left: auto; }
  }
  @media (max-width: 44rem) {
    aside, aside.expanded {
      position: relative;
      width: 100%;
      height: auto;
      padding: .5rem var(--gutter) 0;
      background: transparent;
      border: 0;
      overflow: visible;
    }
    .brand, .expanded .brand { flex-direction: row; justify-content: start; gap: .5rem; }
    .brand strong, .expanded .brand strong { display: block; font-size: 1rem; margin-right: auto; }
    nav { margin: 0; }
    .destinations .extra { display: none; }
    #sidebar-content .mobile { display: flex; }
    #sidebar-content { margin-top: .5rem; padding: .5rem; background: var(--surface); border: 1px solid var(--border); border-radius: 1rem; }
    .destinations {
      position: fixed;
      z-index: 3;
      bottom: 0;
      left: 0;
      right: 0;
      min-height: var(--bar);
      padding: .375rem .5rem calc(.375rem + env(safe-area-inset-bottom));
      background: var(--sidebar);
      border-top: 1px solid var(--border);
      grid-template-columns: repeat(4, minmax(0, 1fr));
      gap: .25rem;
    }
    aside nav .destinations > :is(a, button), aside.expanded nav .destinations > :is(a, button) {
      flex-direction: column;
      justify-content: center;
      padding: .375rem .125rem;
      gap: .25rem;
      font-size: .75rem;
      text-align: center;
    }
    .destinations > :focus-visible { outline-offset: -2px; }
  }
</style>
