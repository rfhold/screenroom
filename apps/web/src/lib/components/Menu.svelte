<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { tick } from 'svelte';
  import type { Library } from '../core/models';
  import { href, libraryHref, type Location } from '../core/navigation';
  import { defaultMethods } from '../core/search';
  import Icon from './Icon.svelte';
  import JellyfinProfile from './JellyfinProfile.svelte';

  let { location, libraries, expanded = $bindable(false), refresh }: {
    location: Location;
    libraries: Library[];
    expanded: boolean;
    refresh: () => void;
  } = $props();
  const searchHref = $derived(href(location, { screen: 'search', query: '', mode: 'All', person: undefined, source: 'all', methods: defaultMethods(), types: undefined, title: undefined }));
  const maintenance = $derived(location.screen === 'maintenance');
  const profile = $derived((page.state as { profile?: boolean }).profile);
  let profileButton: HTMLButtonElement;
  $effect(() => {
    if (profile) return () => {
      void tick().then(() => profileButton?.focus({ preventScroll: true }));
    };
  });
  const destinations = $derived([
    { name: 'home', label: 'Home', href: '/', current: location.screen === 'home' },
    { name: 'search', label: 'Search', href: searchHref, current: location.screen === 'search' },
    { name: 'libraries', label: 'Libraries', href: libraryHref({ id: 'all', title: '' }, location.sourceId), current: location.screen === 'browse' }
  ] as const);
  function openProfile() {
    void goto(page.url.href, { shallow: true, state: { profile: true } });
  }
</script>

<aside class:expanded aria-label="Sidebar" data-rail>
  <div class="brand">
    <img src="/favicon.svg" width="40" height="40" alt="Screenroom" />
    <strong aria-hidden="true">Screenroom</strong>
    <button class="toggle icon-button" aria-label={expanded ? 'Collapse sidebar' : 'Expand sidebar'}
      aria-expanded={expanded} aria-controls="sidebar-content" onclick={() => expanded = !expanded}>
      <Icon name={expanded ? 'close' : 'sidebar'} />
    </button>
  </div>
  <nav aria-label="Main menu">
    <div class="destinations" data-destinations>
      {#each destinations as destination}
        <a class="dot-focus" href={destination.href} aria-current={destination.current ? 'page' : undefined}>
          <Icon name={destination.name} size={24} /><span>{destination.label}</span>
        </a>
      {/each}
      <button bind:this={profileButton} class="profile" onclick={openProfile} aria-haspopup="dialog">
        <Icon name="profile" size={24} /><span>Profile</span>
      </button>
    </div>
    <div id="sidebar-content" hidden={!expanded}>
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
    <a class="maintenance dot-focus" href="/maintenance" aria-label="Maintenance" aria-current={maintenance ? 'page' : undefined} title="Maintenance">
      <Icon name="maintenance" /><span>Maintenance</span>
    </a>
  </nav>
</aside>

<JellyfinProfile open={!!profile} onChanged={refresh} onClose={() => history.back()} />

<style>
  aside {
    position: sticky;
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
  .brand img { border-radius: .75rem; flex: none; }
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
    border-radius: .75rem;
    font-size: .875rem;
    font-weight: 500;
  }
  .destinations > *, .maintenance { flex-direction: column; text-align: center; }
  .maintenance { margin-top: auto; }
  .maintenance span { display: none; }
  nav a:hover, aside button:hover:enabled { background: var(--raised); color: var(--text); }
  nav a:focus-visible, aside button:focus-visible { background: linear-gradient(90deg, transparent, var(--raised) 90%), var(--dots), var(--raised); color: var(--text); }
  nav a[aria-current] { color: var(--you); }
  nav a[aria-current]::before { content: ''; position: absolute; left: 0; top: .625rem; bottom: .625rem; width: 3px; border-radius: 2px; background: var(--you); }
  #sidebar-content { border-top: 1px solid var(--border); padding-top: 1rem; }
  #sidebar-content h2 { margin: .5rem .75rem; color: var(--muted); font-size: .875rem; letter-spacing: 0; }
  #sidebar-content a { color: var(--text); }
  #sidebar-content button { width: 100%; margin-top: .75rem; }
  .expanded nav a, .expanded nav button {
    text-align: left;
    justify-content: flex-start;
    flex-direction: row;
    gap: .875rem;
    padding: .75rem;
    font-size: .9375rem;
  }
  .expanded .maintenance span { display: block; }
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
    .brand, .expanded .brand { flex-direction: row; justify-content: start; gap: .5rem; padding-right: 3.25rem; }
    .brand img { width: 32px; height: 32px; border-radius: .625rem; }
    .brand strong, .expanded .brand strong { display: block; font-size: 1rem; margin-right: auto; }
    nav { margin: 0; }
    .maintenance, .expanded nav .maintenance {
      position: absolute;
      top: .5rem;
      right: var(--gutter);
      padding: .5rem;
      width: 44px;
      justify-content: center;
    }
    .expanded .maintenance span { display: none; }
    #sidebar-content { margin-top: .5rem; padding: .5rem; background: var(--surface); border: 1px solid var(--border); border-radius: 1rem; }
    .destinations {
      position: fixed;
      z-index: 3;
      bottom: 0;
      left: 0;
      right: 0;
      min-height: var(--bar);
      padding: .375rem .5rem calc(.375rem + env(safe-area-inset-bottom));
      background: #000;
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
    .destinations > [aria-current]::before { inset: 0 30% auto; width: auto; height: 3px; }
  }
</style>
