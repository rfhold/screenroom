<script lang="ts">
  import { observeOperation } from '../core/telemetry';
  import { page } from '$app/state';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { onDestroy, onMount, tick } from 'svelte';
  import { rememberView, restoreView, returning, viewReady, clearViews, savePages, savedPages } from '../core/view-history';
  import { registerPlayback } from '../core/playback-lifecycle';
  import { focusControl, moveFocus, remoteKey, returnToContent, selectControl } from '../core/remote';
  import { numberedChildren } from '../core/card-labels';
  import Maintenance from './Maintenance.svelte';
  import type { Item, Library } from '../core/models';
  import { client, newClient, credit, allCredits, item, loadSettings, saveSettings, settingsWarning, configure, scope, records } from '../core/client';
  import { collectPages, IncrementalPages } from '../core/pagination';
  import LoadMore from './LoadMore.svelte';
  import { OwnedReads } from '../core/owned-reads';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { href, itemHref, personHref, libraryHref, readLocation, resolveLocation, grantPlayback, consumePlayback, retainPlaybackIntent, clearPlaybackIntent, safeReturn, type Location } from '../core/navigation';
  import PlaybackScreen from './PlaybackScreen.svelte';
  import type { SearchCapabilities } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import PosterCard from './PosterCard.svelte';
  import Menu from './Menu.svelte';
  import Search from './Search.svelte';
  import Detail from './Detail.svelte';
  import Breadcrumbs from './Breadcrumbs.svelte';
  import Shelf from './Shelf.svelte';
  import Icon from './Icon.svelte';
  import DotIcon from './DotIcon.svelte';
  import Waiting from './Waiting.svelte';
  import { progressError } from '../core/jellyfin.mjs';
  let location = $state<Location>(readLocation(page.url));
  let expanded = $state(false);
  let status = $state('');
  let error = $state('');
  let ready = $state(false);
  let version = $state(0);
  let libraries = $state<Library[]>([]);
  let homeRows = $state<{id: string; title: string; items: Item[]; readError: string}[]>([]);
  let homeScope: ReturnType<typeof scope> | undefined;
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
  let depth = 0;
  let shell: HTMLDivElement;
  let search = $state<Search>();
  let keyboard = false;
  let beginning = $state(false);
  const current = $derived(location.path.at(-1));
  const loadingShape = $derived(page.url.pathname === '/' ? 'shelves' : /^\/(titles|play)\//.test(page.url.pathname) ? 'detail'
    : page.url.pathname === '/libraries' ? 'rows' : 'grid');
  const routeURL = $derived(page.url.origin + page.url.pathname + page.url.search);
  const loadFailure = $derived(page.url.pathname === '/' ? 'Unable to load Screenroom'
    : page.url.pathname === '/search' ? 'Unable to open Search'
    : page.url.pathname.startsWith('/play/') || page.url.pathname.startsWith('/titles/') ? 'Unable to open this title'
    : 'Unable to load libraries');
  afterNavigate(navigation => {
    if (navigation.shallow || !navigation.from?.url || navigation.from.url.href === navigation.to?.url.href) return;
    if (navigation.type === 'popstate') depth = Math.max(0, depth + navigation.delta);
    else if (navigation.type === 'link' || navigation.to?.url.pathname.startsWith('/play/') || (page.state as { filter?: boolean }).filter) depth++;
  });
  beforeNavigate(navigation => {
    if (!navigation.shallow && navigation.to?.url.href !== navigation.from?.url.href) {
      retainPlaybackIntent(navigation.to ? navigation.to.url.pathname + navigation.to.url.search : '');
      if (navigation.from) rememberView(navigation.from.url.pathname + navigation.from.url.search);
      if (navigation.to) {
        const destination = navigation.to.url.pathname + navigation.to.url.search;
        restoreView(destination, navigation.type === 'popstate' || destination === returningTo, keyboard);
      }
      returningTo = '';
      playing = false;
      if (navigation.to && navigation.to.url.pathname !== navigation.from?.url.pathname) {
        if (matchMedia('(max-width: 44rem)').matches) expanded = false;
        status = '';
        ready = false; location = readLocation(navigation.to.url);
        const from = page.url.href;
        // Without this a navigation that is dropped would leave the page loading for good.
        void navigation.complete.catch(() => { if (!ready && page.url.href === from) version++; });
      }
    }
  });
  onMount(() => registerPlayback(() => {
    clearViews();
    clearPlaybackIntent();
    records.clear();
    homeScope = undefined;
  }));
  function play(fromStart = false) {
    if (!location.title) return;
    beginning = fromStart;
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
    if (depth > 0) history.back();
    else void goto(returningTo, { replace: true });
  }
  function back() {
    if (location.screen === 'play') { closePlayer(); return; }
    if (depth > 0) { history.back(); return; }
    const path = location.title ? location.path : location.path.slice(0, -1);
    const parent = path.length ? href(location, { path, title: undefined, screen: 'browse' })
      : location.title || current ? libraryHref(location.library, location.sourceId)
      : location.screen === 'browse' && location.library.id !== 'all' ? libraryHref({ id: 'all', title: '' }, location.sourceId) : '/';
    if (location.screen !== 'home') void goto(parent, { replace: true });
  }
  function keyDown(event: KeyboardEvent) {
    if (event.defaultPrevented || playing) return;
    const key = remoteKey(event);
    if (!key) return;
    keyboard = true;
    const dialog = document.querySelector<HTMLDialogElement>('dialog[open]');
    const active = document.activeElement;
    if (key === 'Back') {
      event.preventDefault();
      if (event.repeat) return;
      if (dialog) { history.back(); return; }
      const disclosure = active?.closest('details[open]');
      if (disclosure instanceof HTMLDetailsElement) {
        disclosure.open = false;
        disclosure.querySelector('summary')?.focus();
      } else if (search?.dismissSettings()) return;
      else if (expanded && (active?.closest('aside') || matchMedia('(max-width: 44rem)').matches)) {
        expanded = false;
        shell.querySelector<HTMLButtonElement>('.toggle')?.focus();
      } else if (!active?.closest('aside') || !returnToContent(shell)) back();
    } else if (key.startsWith('Arrow')) {
      if (moveFocus(key, dialog ?? shell)) event.preventDefault();
    } else if (event.repeat && (key === 'Enter' || key === 'Select')) event.preventDefault();
    else if (selectControl(key, active)) event.preventDefault();
  }
  function revealSelection() {
    const active = document.activeElement;
    if (keyboard && active instanceof HTMLElement && active.matches('main .card:focus-visible')) focusControl(active);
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
    if (url.pathname === '/maintenance') {
      generation++;
      cancelPages();
      location = readLocation(url);
      ready = true;
      void tick().then(() => { if (url.href === activeURL) viewReady(url.pathname + url.search); });
      return;
    }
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
      const sameHome = homeScope?.library_id === context.library_id && homeScope.source_id === context.source_id;
      if (next.screen === 'play') homeScope = undefined;
      let rows: typeof homeRows = [];
      let list: Item[] = [];
      if (next.notFound) {
        location = next;
        ready = true;
        await tick();
        if (current === generation) viewReady(url.pathname + url.search);
        return;
      }
      const detail = next.title ?? next.path.at(-1);
      if (detail) {
        const credits = await allCredits(detail.id, context, operation);
        operation.check();
        detail.cast = credits.filter(person => person.department.toLowerCase() === 'cast').map(credit);
        detail.crew = credits.filter(person => person.department.toLowerCase() !== 'cast').map(credit);
      }
      if (next.title) {
        // Continue watching supplies progress separately from the title record.
        if (sameHome && next.screen !== 'play') {
          const resume = homeRows.find(row => row.id === 'continue-watching')?.items.find(entry => entry.id === next.title?.id);
          next.title.progress ??= resume?.progress;
        }
      } else if (next.screen === 'home') {
        if (sameHome && returning(url.pathname + url.search)) {
          rows = homeRows;
        } else {
          const response = await observeOperation('home', traceParent => operation.read(() => c.get_home(context, traceParent)));
          operation.check();
          rows = response.map(row => ({ id: row.id, title: row.title, readError: row.read_error ? progressError(row.read_error) : '', items: row.items.map(record => { operation.check(); return item(record); }) }));
        }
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
        const parent = next.path.at(-1);
        more = pages.more;
        list = parent && !more && (!snapshot || snapshot.seen.length === 1)
          ? numberedChildren(parent, display()) : display();
      }
      await saveSettings({ scope: context }, () => current === generation, operation);
      operation.check();
      if (current !== generation) return;
      libraries = available;
      searchCapabilities = capabilities;
      metadataOperation = operation;
      if (next.screen === 'home') {
        homeRows = rows;
        homeScope = context;
      }
      items = list; location = next; ready = true;
      if (next.screen === 'play' && arriving) {
        playing = consumePlayback(url.pathname + url.search);
        if (!playing) beginning = false;
      }
      await tick();
      if (current === generation && next.screen !== 'search') viewReady(url.pathname + url.search);
      if (refreshing && (next.title || next.screen !== 'search' || (!next.query.trim() && !next.person))) completeRefresh();
    } catch (cause) {
      if (current !== generation || cause instanceof MetadataCancelled) return;
      operation.stop(cause instanceof Error ? cause : new Error(String(cause)));
      error = 'Try again to reload this page.';
      ready = true;
      refreshing = false;
      status = '';
      await tick();
      if (current === generation) viewReady(url.pathname + url.search);
    }
  }
  function refresh() {
    homeScope = undefined;
    clearViews();
    if (location.screen === 'maintenance') return;
    playing = false; ready = false; refreshing = true; status = 'Refreshing…'; version++;
  }
  function completeRefresh(cause?: string) { if (!refreshing) return; status = cause ? '' : 'Refreshed from server.'; refreshing = false; }
  onDestroy(() => { generation++; metadataOperation?.cancel(); cancelPages(); });
</script>

<svelte:head><title>{location.screen === 'maintenance' ? 'Maintenance' : location.title?.title ?? (location.screen === 'search' ? 'Search' : location.screen === 'home' ? 'Home' : location.path.at(-1)?.title ?? (location.library.id === 'all' ? 'Libraries' : location.library.title))} · Screenroom</title></svelte:head>
<svelte:window onkeydown={keyDown} onpointerdown={() => { keyboard = false; }} onresize={revealSelection} />
<a class="skip-link" href="#main" onclick={event => { event.preventDefault(); document.getElementById('main')?.focus(); }}>Skip to content</a>
<div class="shell" bind:this={shell}>
   <Menu {location} {libraries} bind:expanded {refresh} />
  <main id="main" tabindex="-1" class:detail-page={!!location.title}>
    {#if ready && !error && (location.title || current || location.notFound || (location.screen === 'browse' && location.library.id !== 'all'))}
      <Breadcrumbs {location} onBack={back} />
    {/if}
     {#if status}<p role="status" class="status">{status}</p>{/if}
     {#if $settingsWarning}<p role="status" class="settings-warning">{$settingsWarning}</p>{/if}
     {#if location.screen === 'maintenance'}<Maintenance />
     {:else if error}<section role="alert" class="notice"><DotIcon name="warning" tone="#ff7a69" /><h1>{loadFailure}</h1><p>{error}</p><button class="primary" onclick={() => { ready = false; version++; }}><Icon name="refresh" />Retry</button></section>
     {:else if !ready}<Waiting shape={loadingShape} label="Loading Screenroom…" />
      {:else if location.notFound}<section class="notice"><DotIcon name="search" tone="#9599a2" /><h1>Not found</h1><p>{page.url.pathname.startsWith('/libraries/') ? 'This library is unavailable.' : 'This title is unavailable in the current library.'}</p><a class="button primary" data-entry href="/libraries">Browse libraries</a></section>
     {:else if location.screen === 'play' && location.title}
       {#if playing}
         <PlaybackScreen itemId={location.title.id} title={location.title.title} context={scope(location.library.id, location.sourceId)} {beginning} onClose={closePlayer} />
       {:else}
         <Detail item={location.title} personLink={person => personHref(location, person)} onPlay={fromStart => { beginning = !!fromStart; playing = true; }} />
         <button onclick={closePlayer}>Back to details</button>
       {/if}
    {:else if location.title}
      {#key `${location.title.id}:${location.sourceId}:${location.library.id}`}<Detail item={location.title} personLink={person => personHref(location, person)} onPlay={play} />{/key}
    {:else if location.screen === 'search'}
      {#if searchCapabilities && metadataOperation}<Search bind:this={search} {location} {libraries} capabilities={searchCapabilities} operation={metadataOperation} refreshVersion={version} onBack={back} onReadComplete={completeRefresh} onRetry={() => version++} />{/if}
    {:else}
       {#if current}
         <Detail item={current} personLink={person => personHref(location, person)} />
         {#if items.length}<h2>{current.kind === 'Series' ? 'Seasons' : 'Episodes'}</h2>{/if}
       {:else}
         <div class="page-header" class:sr-only={location.screen === 'home'}><h1>{location.screen === 'home' ? 'Home' : location.library.id === 'all' ? 'Libraries' : location.library.title}</h1>
         </div>
       {/if}
      {#if location.screen === 'home'}
          {#if libraries.length <= 1 && !homeRows.some(row => row.items.length || row.readError)}
           <section class="notice"><DotIcon name="libraries" /><h2>Your library starts here</h2><p>No libraries are available. Add your Jellyfin server to get started.</p><a class="button primary" data-entry href="/maintenance">Add server</a></section>
         {:else if !homeRows.some(row => row.items.length || row.readError)}
           <p>No titles to show on Home. Browse your libraries to find a title.</p>
         {/if}
        <div class="rows">{#each homeRows as row (row.id || row.title)}
           {#if row.items.length || row.readError}
             <Shelf {row} {location} {refresh} />
           {/if}
        {/each}</div>
       {:else if location.library.id === 'all' && !location.path.length}
         {#if libraries.length <= 1}<p>No libraries are available.</p>
         {:else}
           <ul class="library-list">
             {#each libraries.filter(library => library.id !== 'all') as library}
               <li><a class="dot-focus" data-entry href={libraryHref(library, location.sourceId)}>{library.title}<Icon name="right" size={20}/></a></li>
             {/each}
           </ul>
         {/if}
       {:else}
         {#if !items.length && !more}<p>No titles to show here.</p>{/if}
         <div class="grid catalog" class:episodes={current?.kind === 'Season'} aria-label="Catalog">{#each items as item (item.id)}<PosterCard {item} href={itemHref(location, item)} seasonContext={location.path.at(-1)?.kind === 'Season' && item.parent === location.path.at(-1)?.id} />{/each}</div>
         <LoadMore {more} loading={loadingMore} error={pageError} load={loadMore} />
       {/if}
    {/if}
   </main>
</div>

<style>
  .shell { display: flex; min-height: 100svh; }
  main { flex: 1; min-width: 0; padding: 1.5rem var(--gutter) calc(3rem + var(--bar)); }
  .page-header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .75rem; min-height: 44px; margin-bottom: 1.25rem; }
  .page-header.sr-only { position: absolute; min-height: 0; margin: 0; }
  .rows { display: grid; gap: 1.5rem; }
  .notice { display: grid; justify-items: center; text-align: center; max-width: 32rem; margin: 12vh auto 0; color: var(--muted); }
  .notice :is(h1, h2) { color: var(--text); margin-top: 1rem; }
  .notice p { margin: .75rem 0 1.5rem; }
  .library-list { max-width: 60rem; margin: 0; padding: 0; list-style: none; }
  .library-list a { display: flex; align-items: center; justify-content: space-between; gap: 1rem; min-height: 3.75rem; padding: .75rem 1.25rem; color: var(--soft); font-size: 1.125rem; text-decoration: none; border-radius: .625rem; }
  .library-list a:hover { background: var(--raised); color: var(--text); }
  .library-list li + li { border-top: 1px solid var(--border); }
  .episodes { grid-template-columns: repeat(auto-fill, minmax(min(100%, 16rem), 1fr)); }
  .status, .settings-warning { color: var(--muted); font-size: .9375rem; margin: 0 0 1.25rem; }
  .skip-link { position: fixed; top: 8px; left: 16px; padding: 10px; background: var(--surface); color: var(--text); transform: translateY(-200%); z-index: 4; }
  .skip-link:focus { transform: none; }
  @media (max-width: 44rem) {
    .shell { flex-direction: column; }
    main { padding-top: 1rem; }
    .page-header { margin-bottom: 1rem; }
    .rows { gap: 1.75rem; }
  }
</style>
