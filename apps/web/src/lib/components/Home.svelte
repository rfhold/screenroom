<script lang="ts">
  import { observeOperation } from '../core/telemetry';
  import { page } from '$app/state';
  import { beforeNavigate, goto } from '$app/navigation';
  import { onDestroy, onMount, tick } from 'svelte';
  import { rememberView, restoreView, viewReady, clearViews, savePages, savedPages } from '../core/view-history';
  import { registerPlayback } from '../core/playback-lifecycle';
  import Maintenance from './Maintenance.svelte';
  import type { Item, Library } from '../core/models';
  import { client, newClient, credit, allCredits, item, loadSettings, saveSettings, settingsWarning, configure, scope } from '../core/client';
  import { collectPages, IncrementalPages } from '../core/pagination';
  import LoadMore from './LoadMore.svelte';
  import { OwnedReads } from '../core/owned-reads';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { href, itemHref, libraryHref, readLocation, resolveLocation, grantPlayback, consumePlayback, retainPlaybackIntent, clearPlaybackIntent, safeReturn, type Location } from '../core/navigation';
  import PlaybackScreen from './PlaybackScreen.svelte';
  import type { SearchCapabilities } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import PosterCard from './PosterCard.svelte';
  import Menu from './Menu.svelte';
  import Search from './Search.svelte';
  import Detail from './Detail.svelte';
  import Breadcrumbs from './Breadcrumbs.svelte';
  import { progressError } from '../core/jellyfin.mjs';
  let location = $state<Location>(readLocation(page.url));
  let expanded = $state(false);
  let status = $state('');
  let error = $state('');
  let ready = $state(false);
  let version = $state(0);
  let libraries = $state<Library[]>([]);
  let homeRows = $state<{title: string; items: Item[]; readError: string}[]>([]);
  let items = $state<Item[]>([]);
  let generation = 0;
  let searchCapabilities = $state<SearchCapabilities>();
  let refreshing = $state(false);
  let metadataOperation = $state<MetadataOperation>();
  let more = $state(false);
  let loadingMore = $state(false);
  let pageError = $state('');
  let loadMore = $state<() => void>(() => {});
  let cancelPages = () => {};
  let playing = $state(false);
  let activeURL = '';
  let loadedVersion = -1;
  let returningTo = '';
  const routeURL = $derived(page.url.href);
  const loadFailure = $derived(page.url.pathname === '/' ? 'Unable to load Screenroom'
    : page.url.pathname === '/search' ? 'Unable to open Search'
    : page.url.pathname.startsWith('/play/') || page.url.pathname.startsWith('/titles/') ? 'Unable to open this title'
    : 'Unable to load libraries');
  beforeNavigate(navigation => {
    if (navigation.to?.url.href !== navigation.from?.url.href) {
      retainPlaybackIntent(navigation.to ? navigation.to.url.pathname + navigation.to.url.search : '');
      if (navigation.from) rememberView(navigation.from.url.pathname + navigation.from.url.search);
      if (navigation.to) {
        const destination = navigation.to.url.pathname + navigation.to.url.search;
        restoreView(destination, navigation.type === 'popstate' || destination === returningTo);
      }
      returningTo = '';
      playing = false;
      if (navigation.to && navigation.to.url.pathname !== navigation.from?.url.pathname) {
        ready = false; location = readLocation(navigation.to.url);
      }
    }
  });
  onMount(() => registerPlayback(() => { clearViews(); clearPlaybackIntent(); }));
  function play() {
    if (!location.title) return;
    const query = new URLSearchParams();
    if (location.sourceId) query.set('source_id', location.sourceId);
    if (location.library.id !== 'all') query.set('library', location.library.id);
    query.set('return', page.url.pathname + page.url.search);
    const destination = `/play/${encodeURIComponent(location.title.id)}?${query}`;
    grantPlayback(destination);
    void goto(destination);
  }
  function closePlayer() {
    playing = false;
    const fallback = href(location, { screen: 'browse' });
    returningTo = safeReturn(page.url.searchParams.get('return'), fallback);
    void goto(returningTo, { replace: true });
  }
  $effect(() => {
    const url = new URL(routeURL);
    const revision = version;
    const arriving = activeURL !== url.href;
    if (!arriving && loadedVersion === revision) return;
    loadedVersion = revision;
    if (arriving) { playing = false; activeURL = url.href; }
    if (url.pathname === '/' && ['screen', 'title', 'series', 'season', 'library'].some(key => url.searchParams.has(key))) {
      const p = url.searchParams;
      const id = p.get('title') || p.get('season') || p.get('series');
      const path = id ? `/titles/${encodeURIComponent(id)}` : p.get('screen') === 'maintenance' ? '/maintenance' : p.get('screen') === 'search' ? '/search' : p.get('screen') === 'browse' ? `/libraries${p.get('library') && p.get('library') !== 'all' ? `/${encodeURIComponent(p.get('library')!)}` : ''}` : '/';
      for (const key of ['screen', 'title']) p.delete(key);
      for (const key of ['series', 'season']) if (p.get(key) === id) p.delete(key);
      if (path === '/' || path.startsWith('/libraries')) p.delete('library');
      void goto(path + (p.size ? `?${p}` : ''), { replace: true });
      return;
    }
    if (url.pathname === '/maintenance') { generation++; cancelPages(); location = readLocation(url); ready = true; return; }
    const current = ++generation;
    cancelPages();
    more = false; loadingMore = false; pageError = '';
    const operation = new MetadataOperation(() => current === generation);
    void load(url, current, operation, arriving);
    return () => { operation.cancel(); cancelPages(); };
  });
  async function load(url: URL, current: number, operation: MetadataOperation, arriving: boolean) {
    try {
      error = '';
      const c = await operation.read(client);
      operation.check();
      if (refreshing) c.invalidate_reads();
      const prefs = await loadSettings(operation);
      const sourceId = url.searchParams.get('source_id') ?? prefs.scope?.source_id ?? '';
       const [availableRecords, capabilities] = await operation.read(() => Promise.all([
        collectPages(async page => { const response = await c.list_libraries(sourceId, page); return { entries: response.libraries, next_page_token: response.next_page_token }; }, undefined, entry => entry.id, operation),
         operation.read(() => c.get_search_capabilities()),
      ]));
      const available = [{ id: 'all', title: 'All libraries' }, ...availableRecords];
      operation.check();
      if (current !== generation) return;
      configure(available, capabilities);
      const next = await resolveLocation(url, operation);
      operation.check();
      if (current !== generation) return;
      const context = scope(next.library.id, next.sourceId);
      let rows: typeof homeRows = [];
      let list: Item[] = [];
      if (next.notFound) {
        location = next; ready = true; return;
      } else if (next.title) {
        const credits = await allCredits(next.title.id, context, operation);
        operation.check();
        const cast = credits.filter(person => person.department.toLowerCase() === 'cast').map(credit);
        const crew = credits.filter(person => person.department.toLowerCase() !== 'cast').map(credit);
        operation.check();
        next.title.cast = cast; next.title.crew = crew;
      } else if (next.screen === 'home') {
        const response = await observeOperation('home', traceParent => operation.read(() => c.get_home(context, traceParent)));
        operation.check();
        rows = response.map(row => ({ title: row.title, readError: row.read_error ? progressError(row.read_error) : '', items: row.items.map(record => { operation.check(); return item(record); }) }));
      } else if (next.screen === 'browse' && (next.library.id !== 'all' || next.path.length)) {
        const owned = await operation.read(newClient);
        if (current !== generation) { owned.free(); return; }
        const reads = new OwnedReads(owned);
        const isCurrent = () => current === generation && operation.active() && !operation.stopped;
        const pages = new IncrementalPages(async page => {
          const response = await observeOperation('catalog', traceParent => reads.read(() => next.path.length ? owned.list_children(next.path.at(-1)!.id, page, context, traceParent) : owned.list_library_items(context, page, traceParent)));
          return { entries: response.items, next_page_token: response.next_page_token };
        }, isCurrent);
        const viewKey = url.pathname + url.search;
        const snapshot = refreshing ? undefined : savedPages<Parameters<typeof item>[0]>(viewKey);
        if (snapshot) pages.restore(snapshot);
        let disposed = false;
        cancelPages = () => { if (disposed) return; disposed = true; pages.cancel(); reads.dispose(); };
        const display = () => pages.entries.map(item).filter(record => next.path.length || !record.parent);
        loadMore = async () => {
          if (!isCurrent() || pages.loading || !pages.more) return;
          loadingMore = true; pageError = '';
          try { await pages.load(); if (isCurrent()) { items = display(); savePages(viewKey, pages.snapshot()); } }
          catch (cause) { if (isCurrent() && !(cause instanceof MetadataCancelled)) pageError = 'Could not load more titles.'; }
          finally { if (isCurrent()) { loadingMore = false; more = pages.more; } }
        };
        if (!snapshot) await pages.load(operation);
        savePages(viewKey, pages.snapshot());
        operation.check();
        list = display(); more = pages.more;
      }
      await saveSettings({ scope: context }, () => current === generation, operation);
      operation.check();
      if (current !== generation) return;
      libraries = available;
      searchCapabilities = capabilities;
      metadataOperation = operation;
      homeRows = rows; items = list; location = next; ready = true;
      if (next.screen === 'play' && arriving) playing = consumePlayback(url.pathname + url.search);
      await tick();
      if (current === generation && next.screen !== 'search') viewReady(url.pathname + url.search);
      if (refreshing && (next.title || next.screen !== 'search' || !next.query.trim())) completeRefresh();
    } catch (cause) { if (current === generation && !(cause instanceof MetadataCancelled)) { operation.stop(cause instanceof Error ? cause : new Error(String(cause))); error = 'Try again to reload this page.'; ready = true; refreshing = false; status = ''; } }
  }
  function refresh() { clearViews(); playing = false; ready = false; refreshing = true; status = 'Refreshing…'; version++; }
  function completeRefresh(cause?: string) { if (!refreshing) return; status = cause ? '' : 'Refreshed from server.'; refreshing = false; }
  onDestroy(() => { generation++; metadataOperation?.cancel(); cancelPages(); });
</script>

<svelte:head><title>{location.screen === 'maintenance' ? 'Maintenance' : location.title?.title ?? (location.screen === 'search' ? 'Search' : location.screen === 'home' ? 'Home' : location.path.at(-1)?.title ?? (location.library.id === 'all' ? 'Libraries' : location.library.title))} · Screenroom</title></svelte:head>
<a class="skip-link" href="#main">Skip to content</a>
<div class="shell">
   <Menu {location} {libraries} bind:expanded {refresh} />
  <main id="main" tabindex="-1" class:detail-page={!!location.title}>
    {#if location.screen !== 'maintenance'}<Breadcrumbs {location} />{/if}
     {#if status}<p role="status" class="status">{status}</p>{/if}
     {#if $settingsWarning}<p role="status" class="settings-warning">{$settingsWarning}</p>{/if}
     {#if location.screen === 'maintenance'}<Maintenance />
     {:else if error}<section role="alert"><h1>{loadFailure}</h1><p>{error}</p><button onclick={() => version++}>Retry</button></section>
     {:else if !ready}<p role="status">Loading Screenroom…</p>
     {:else if location.notFound}<section><h1>Not found</h1><p>{page.url.pathname.startsWith('/libraries/') ? 'This library is unavailable.' : 'This title is unavailable in the current library.'}</p><a href="/libraries">Browse libraries</a></section>
     {:else if location.screen === 'play' && location.title}
       <h1>{location.title.title}</h1><button onclick={() => playing = true}>Play</button><button onclick={closePlayer}>Back to details</button>
       {#if playing}<PlaybackScreen itemId={location.title.id} title={location.title.title} context={scope(location.library.id, location.sourceId)} onClose={closePlayer} />{/if}
    {:else if location.title}
      {#key `${location.title.id}:${location.sourceId}:${location.library.id}`}<Detail item={location.title} context={scope(location.library.id, location.sourceId)} onPlay={play} />{/key}
    {:else if location.screen === 'search'}
      {#if searchCapabilities && metadataOperation}<Search {location} capabilities={searchCapabilities} operation={metadataOperation} refreshVersion={version} onReadComplete={completeRefresh} onRetry={() => version++} />{/if}
    {:else}
       <div class="page-header"><h1>{location.screen === 'home' ? 'Home' : location.path.at(-1)?.title ?? (location.library.id === 'all' ? 'Libraries' : location.library.title)}</h1>
        {#if location.screen === 'home'}<a class="button browse" href="/libraries">Browse libraries</a>{/if}
      </div>
      {#if location.screen === 'home'}
         {#if libraries.length <= 1 && !homeRows.some(row => row.items.length)}
           <section class="empty-library"><h2>Your library starts here</h2><p>No libraries are available. Add your Jellyfin server to get started.</p><a class="button" href="/maintenance">Add server</a></section>
         {:else if !homeRows.some(row => row.items.length || row.readError)}
           <p>No titles to show on Home. Browse your libraries to find a title.</p>
         {/if}
        <div class="rows">{#each homeRows as row, index (row.title)}
           {#if row.items.length || row.readError}
             <section aria-labelledby={`row-${index}`}><h2 id={`row-${index}`}>{row.title}</h2>{#if row.readError}<p role="alert">{row.readError}</p><button onclick={refresh}>Retry</button>{/if}{#if row.items.length}<div class="poster-row">{#each row.items as item (item.id)}<PosterCard {item} href={itemHref(location, item)} />{/each}</div>{/if}</section>
           {/if}
        {/each}</div>
       {:else if location.library.id === 'all' && !location.path.length}
         {#if libraries.length <= 1}<p>No libraries are available.</p>
         {:else}<ul>{#each libraries.filter(library => library.id !== 'all') as library}<li><a href={libraryHref(library, location.sourceId)}>{library.title}</a></li>{/each}</ul>{/if}
       {:else}
         {#if !items.length && !more}<p>No titles to show here.</p>{/if}
         <div class="grid catalog" aria-label="Catalog">{#each items as item (item.id)}<PosterCard {item} href={itemHref(location, item)} seasonContext={location.path.at(-1)?.kind === 'Season' && item.parent === location.path.at(-1)?.id} />{/each}</div>
         <LoadMore {more} loading={loadingMore} error={pageError} load={loadMore} />
       {/if}
    {/if}
   </main>
</div>

<style>
  .shell { display: flex; min-height: 100svh; }
  main { flex: 1; min-width: 0; padding: 24px 32px 40px; }
  .page-header { display: flex; align-items: center; justify-content: space-between; gap: 16px; min-height: 40px; }
  .browse { font-size: 13px; }
  .rows { display: grid; gap: 30px; margin-top: 32px; }
  section { min-width: 0; }
  h2 { margin: 0 0 16px 12px; }
  .poster-row { display: grid; grid-auto-flow: column; grid-auto-columns: 160px; gap: 28px; overflow-x: auto; padding: 8px 12px 16px; overscroll-behavior-x: contain; scrollbar-width: thin; scrollbar-color: #ffffff25 transparent; }
  .catalog { margin-top: 32px; }
  .status { color: var(--muted); font-size: 13px; }
  .skip-link { position: absolute; top: 8px; left: 16px; padding: 10px; background: var(--surface); color: var(--text); transform: translateY(-200%); z-index: 1; }
  .skip-link:focus { transform: none; }
  @media (max-width: 600px) {
    .shell { flex-direction: column; }
    main { padding: 20px 16px 32px; }
    .page-header { flex-wrap: wrap; gap: 12px; }
    .rows { margin-top: 28px; }
    h2 { font-size: 20px; margin-left: 8px; }
    .poster-row { padding-left: 8px; padding-right: 8px; }
  }
</style>
