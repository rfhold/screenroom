<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { savedPages, savePages, viewReady, restoreFilters } from '../core/view-history';
  import { focusControl, remoteKey } from '../core/remote';
  import { beforeNavigate, goto } from '$app/navigation';
  import { href, itemHref, type Location } from '../core/navigation';
  import { defaultTypes, loadTypes, saveTypes, search, type Types, type Methods, type Source } from '../core/search';
  import { client, newClient, saveSettings } from '../core/client';
  import type { SearchCapabilities } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import type { Item, Library } from '../core/models';
  import Icon from './Icon.svelte';
  import PosterCard from './PosterCard.svelte';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { IncrementalPages } from '../core/pagination';
  import LoadMore from './LoadMore.svelte';
  import Waiting from './Waiting.svelte';
  import { OwnedReads } from '../core/owned-reads';

  let { location: route, libraries, capabilities, operation, refreshVersion = 0, onReadComplete, onRetry }: { location: Location; libraries: Library[]; capabilities: SearchCapabilities; operation: MetadataOperation; refreshVersion?: number; onReadComplete: (error?: string) => void; onRetry: () => void } = $props();
  let pending = $state<Location | null>(null);
  let revision = 0;
  let generation = 0;
  let active = true;
  let queue = Promise.resolve();
  let issuedHref: string | undefined;
  const location = $derived(pending ?? route);
  const routeKey = $derived(page.url.pathname + page.url.search);
  let savedTypes = $state(defaultTypes());
  const types = $derived.by(() => {
    const selected = Object.fromEntries(Object.entries(location.types ?? savedTypes).map(([key, value]) => [key, value && capabilities.types.includes(key)])) as Types;
    if (!Object.values(selected).some(Boolean) && capabilities.types[0]) selected[capabilities.types[0] as keyof Types] = true;
    return selected;
  });
  const methods = $derived.by(() => {
    const selected = Object.fromEntries(Object.entries(location.methods).map(([key, value]) => [key, value && capabilities.methods.includes(key === 'titleOnly' ? 'title_only' : key)])) as Methods;
    if (![selected.text, selected.fuzzy, selected.semantic].some(Boolean)) {
      const first = capabilities.methods.find(method => method !== 'title_only');
      if (first) selected[first as keyof Methods] = true;
    }
    return selected;
  });
  let settled = $state('');
  let options = $state(restoreFilters());
  let input: HTMLInputElement;
  let settingsButton: HTMLButtonElement;
  let submitted: string | undefined;
  export function dismissSettings() {
    if (!options) return false;
    options = false;
    settingsButton.focus();
    return true;
  }
  function queryKey(event: KeyboardEvent) {
    if (!['Enter', 'Select'].includes(remoteKey(event))) return;
    event.preventDefault();
    if (event.repeat) return;
    if (!location.query.trim()) { focusControl(settingsButton); return; }
    submitted = location.query;
    if (resultsVisible) focusResult();
  }
  function focusResult() {
    if (submitted === location.query && document.activeElement === input) {
      const result = document.querySelector<HTMLElement>('[aria-label="Search results"] a');
      if (result) focusControl(result);
    }
    submitted = undefined;
  }
  let results = $state<Item[]>([]);
  let searching = $state(false);
  let error = $state('');
  let searchStatus = $state('');
  const resultsVisible = $derived(!searching && !error && !!location.query.trim() && location.query === settled);
  const searchLabel = $derived(location.library.id === 'all' ? 'Search all libraries' : `Search ${location.library.title}`);
  const maximumQueryLength = $derived(capabilities?.maximum_query_length ?? 160);
  const typeLabels: Record<string, string> = { Movie: 'Movies', Series: 'Shows', Episode: 'Episodes' };
  const methodLabels: Record<string, string> = { title_only: 'Title only', text: 'Text (titles and metadata)', fuzzy: 'Fuzzy titles', semantic: 'Semantic' };
  const methodKeys: Record<string, keyof Methods> = { title_only: 'titleOnly', text: 'text', fuzzy: 'fuzzy', semantic: 'semantic' };
  const sourceLabels: Record<string, string> = { all: 'All catalogs', jellyfin: 'Jellyfin' };
  let searchGeneration = 0;
  let lastRefresh = -1;
  let searchClient: Awaited<ReturnType<typeof client>> | undefined;
  let more = $state(false);
  let loadingMore = $state(false);
  let pageError = $state('');
  let loadMore = $state<() => void>(() => {});

  onMount(() => {
    input.focus();
    const budget = operation;
    void loadTypes(budget).then(value => { budget.check(); if (!active) return; savedTypes = value; if (!route.types && revision === 0) navigate({ types: value }, true); }).catch(cause => { if (active && budget.active() && !(cause instanceof MetadataCancelled)) error = 'Could not load search settings.'; });
  });
  onDestroy(() => { active = false; searchGeneration++; searchClient?.cancel_all(); });
  beforeNavigate(navigation => {
    if (navigation.shallow) return;
    if (navigation.type !== 'goto' || navigation.to?.url.href !== issuedHref) { generation++; revision++; pending = null; }
  });
  $effect(() => { if (pending && href(route) === href(pending)) pending = null; });
  $effect(() => {
    const query = location.query;
    const viewKey = routeKey;
    const library = location.library; const selectedTypes = types; const selectedMethods = methods; const source = location.source; const sourceId = location.sourceId;
    if (lastRefresh !== refreshVersion) { searchClient?.invalidate_reads(); lastRefresh = refreshVersion; }
    const current = ++searchGeneration;
    searchClient?.cancel_all();
    results = []; searching = !!query.trim(); error = ''; more = false; loadingMore = false; pageError = ''; searchStatus = '';
    const budget = operation;
    let pages: IncrementalPages<Item> | undefined;
    let owned: Awaited<ReturnType<typeof client>> | undefined;
    let reads: OwnedReads | undefined;
    const isCurrent = () => active && current === searchGeneration && budget.active();
    if (href(location) !== href(route)) return;
    const timer = setTimeout(async () => {
      try {
        budget.check();
        if (query.trim()) {
          owned = await budget.read(newClient);
          if (!isCurrent()) { owned.free(); return; }
          searchClient = owned;
          reads = new OwnedReads(owned);
          const transport = { search: (request: Parameters<NonNullable<typeof owned>['search']>[0]) => reads!.read(() => owned!.search(request)) };
          pages = new IncrementalPages(async page => {
            const response = await search(query, library, selectedTypes, selectedMethods, source, transport, isCurrent, sourceId, new MetadataOperation(isCurrent), page);
            if (isCurrent() && response.degradation) searchStatus = 'Search by meaning is unavailable for some or all results.';
            return response;
          }, isCurrent);
          const pager = pages;
          const snapshot = savedPages<Item>(viewKey);
          if (snapshot) { pager.restore(snapshot); searchStatus = snapshot.status ?? ''; }
          loadMore = async () => {
            if (!isCurrent() || pager.loading || !pager.more) return;
            loadingMore = true; pageError = '';
            try { await pager.load(); if (isCurrent()) { results = pager.entries; savePages(viewKey, { ...pager.snapshot(), status: searchStatus }); } }
            catch (cause) { if (isCurrent() && !(cause instanceof MetadataCancelled)) pageError = 'Could not load more results.'; }
            finally { if (isCurrent()) { loadingMore = false; more = pager.more; } }
          };
          if (!snapshot) await pager.load(budget);
          savePages(viewKey, { ...pager.snapshot(), status: searchStatus });
          if (isCurrent()) { results = pager.entries; more = pager.more; }
        }
        budget.check();
        if (isCurrent()) {
          settled = query;
          searching = false;
          onReadComplete();
          await tick();
          if (isCurrent()) { viewReady(viewKey); focusResult(); }
        }
      } catch (cause) { if (active && current === searchGeneration && budget.active() && !(cause instanceof MetadataCancelled)) { error = 'Could not complete the search.'; searching = false; onReadComplete(error); } }
    }, !query.trim() || savedPages(viewKey) ? 0 : Math.max(0, Math.min(350, budget.deadline - budget.now())));
    return () => { clearTimeout(timer); searchGeneration++; pages?.cancel(); reads?.dispose(); if (searchClient === owned) searchClient = undefined; };
  });
  function navigate(changes: Partial<Location>, replace = false) {
    const next = { ...location, types, ...changes };
    void saveSettings({ source: next.source, types: { movie: next.types.Movie, series: next.types.Series, episode: next.types.Episode }, methods: { title_only: next.methods.titleOnly, text: next.methods.text, fuzzy: next.methods.fuzzy, semantic: next.methods.semantic } }).catch(() => error = 'Could not save search settings.');
    pending = next;
    const current = ++revision;
    const batch = generation;
    queue = queue.then(async () => {
      if (!active || batch !== generation || (replace && current !== revision)) return;
      const destination = href(next);
      issuedHref = new URL(destination, window.location.origin).href;
      try { await goto(destination, { replace, reset: false, state: { filter: !replace } }); }
      finally { issuedHref = undefined; }
    });
  }
  function updateQuery(query: string) {
    submitted = undefined;
    navigate({ query: query.slice(0, maximumQueryLength) }, true);
  }
  function toggleType(key: keyof Types) {
    if (types[key] && Object.values(types).filter(Boolean).length === 1) return;
    const next = { ...types, [key]: !types[key] };
    savedTypes = next;
    void saveTypes(next).catch(() => error = 'Could not save search settings.');
    navigate({ types: next });
  }
  function toggleMethod(key: keyof Methods) {
    if (key === 'semantic' && methods.titleOnly) return;
    if (key !== 'titleOnly' && methods[key] && [methods.text, methods.fuzzy, methods.semantic].filter(Boolean).length === 1) return;
    const next = { ...methods, [key]: !methods[key] };
    if (next.titleOnly) { next.semantic = false; if (!next.text && !next.fuzzy) next.text = true; }
    navigate({ methods: next });
  }
</script>

<h1>Search</h1>
<div class="search-toolbar" aria-busy={pending !== null || searching}>
  <div class="query">
    <div class="field">
      <Icon name="search" />
      <input data-entry bind:this={input} type="search" aria-label={searchLabel} placeholder={searchLabel} maxlength={maximumQueryLength} enterkeyhint="search" value={location.query} onkeydown={queryKey} oninput={(event) => updateQuery(event.currentTarget.value)} />
      {#if location.query}<button class="icon-button" aria-label="Clear search" title="Clear search" onclick={() => { updateQuery(''); settled = ''; input.focus(); }}><Icon name="close" size={20}/></button>{/if}
    </div>
    <button bind:this={settingsButton} class="settings" aria-label="Search settings" title="Search settings" aria-expanded={options} aria-controls={options ? 'search-settings' : undefined} onclick={() => options = !options}>
      <Icon name="filter" /><span>Search settings</span>
    </button>
  </div>
  {#if options}
    <section id="search-settings" class="settings-panel" aria-label="Search settings">
      <div class="source-control">
        {#if libraries.length > 1}
          <label>Library
            <select value={location.library.id} onchange={event => navigate({ library: libraries.find(l => l.id === event.currentTarget.value)! })}>
              {#each libraries as library}<option value={library.id}>{library.title}</option>{/each}
            </select>
          </label>
        {/if}
        {#if capabilities.sources.length > 1}<label>Catalog
          <select id="catalog-source" value={location.source} onchange={(event) => navigate({ source: event.currentTarget.value as Source })}>{#each capabilities?.sources ?? [] as source}<option value={source}>{sourceLabels[source] ?? source}</option>{/each}</select>
        </label>{/if}
      </div>
      <section aria-label="Media types; keep at least one selected">
        <h2>Media types</h2>
        <div class="controls">
          {#each capabilities?.types ?? [] as key}
            <label><input type="checkbox" checked={types[key as keyof Types]} disabled={types[key as keyof Types] && Object.values(types).filter(Boolean).length === 1} onchange={() => toggleType(key as keyof Types)} />{typeLabels[key] ?? key}</label>
          {/each}
        </div>
      </section>
      <section aria-label="Search methods">
        <h2>Search methods</h2>
        <p class="muted">Choose at least one method.{capabilities.methods.includes('semantic') ? ' Semantic search matches by meaning.' : ''}</p>
        {#each capabilities?.methods ?? [] as method}
          {@const key = methodKeys[method]}
          <label class="option"><input type="checkbox" checked={methods[key]} disabled={(key === 'semantic' && methods.titleOnly) || (key !== 'titleOnly' && methods[key] && [methods.text, methods.fuzzy, methods.semantic].filter(Boolean).length === 1)} onchange={() => toggleMethod(key)} /><span>{method === 'text' && methods.titleOnly ? 'Text (titles only)' : methodLabels[method] ?? method}{#if key === 'titleOnly'}<small>Limit text to titles and turn off Semantic.</small>{/if}</span></label>
        {/each}
      </section>
      <button class="primary" onclick={dismissSettings}>Done</button>
    </section>
  {/if}
</div>
<div aria-live="polite" aria-atomic="true" class="result-status">
  {#if error}<span role="alert">{error}</span><button onclick={onRetry}>Retry search</button>
  {:else if !location.query.trim()}Enter a title or search terms.
  {:else if searching || location.query !== settled}Searching titles…
  {:else if results.length === 0 && !more}{location.library.id === 'all' ? 'No matches.' : `No matches in ${location.library.title}.`} Try another search.
  {:else if results.length > 0}{results.length} loaded in {location.library.title}{/if}
</div>
{#if !searching && !error && location.query.trim() && searchStatus}<p role="status" class="muted">{searchStatus}</p>{/if}
{#if searching && !error}<Waiting shape="grid" label="" />{/if}
{#if resultsVisible}
  <div class="grid" aria-label="Search results">{#each results as item (item.id)}<PosterCard {item} href={itemHref(location, item)} />{/each}</div>
  <LoadMore {more} loading={loadingMore} error={pageError} load={loadMore} />
{/if}

<style>
  .search-toolbar { margin-top: 1rem; max-width: 54rem; }
  .query { display: flex; gap: .75rem; }
  .field { display: flex; align-items: center; position: relative; flex: 1; min-width: 0; color: var(--muted); }
  .field :global(> svg) { position: absolute; left: .875rem; pointer-events: none; }
  .field input[type='search'] { width: 100%; min-height: 52px; color: var(--text); padding: .75rem 3rem; font-size: 1.125rem; }
  .field input::-webkit-search-cancel-button { display: none; }
  .field .icon-button { position: absolute; right: .25rem; background: transparent; }
  .settings[aria-expanded='true'] { border-color: var(--you); }
  .result-status { display: flex; flex-wrap: wrap; align-items: center; gap: 1rem; color: var(--muted); margin: 1rem 0; font-size: .9375rem; }
  .settings-panel { background: var(--surface); border: 1px solid var(--border); border-radius: 1rem; padding: 1.25rem; margin-top: 1rem; }
  .source-control { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr)); gap: var(--gap); }
  .source-control label { font-weight: 600; min-width: 0; }
  select { display: block; width: 100%; margin-top: .5rem; font-weight: 400; }
  .settings-panel h2 { font-size: 1rem; margin: 0; }
  .settings-panel p { font-size: .875rem; margin: .5rem 0; }
  .settings-panel > section { border-top: 1px solid var(--border); padding-top: 1rem; margin-top: 1rem; }
  .controls { display: flex; flex-wrap: wrap; column-gap: 1.5rem; margin-top: .5rem; }
  .controls label, .option { display: flex; align-items: center; gap: .75rem; min-height: 44px; font-size: .9375rem; }
  .option small { display: block; font-size: .875rem; color: var(--muted); }
  .primary { margin-top: 1rem; }
  @media (max-width: 44rem) {
    .search-toolbar { margin-top: 1.25rem; }
    .settings { padding-inline: .875rem; }
    .settings span { display: none; }
    .field input[type='search'] { font-size: 1rem; }
    .settings-panel { padding: 1rem; }
  }
</style>
