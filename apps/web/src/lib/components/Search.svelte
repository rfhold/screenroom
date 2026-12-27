<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { savedPages, savePages, viewReady, restoreFilters, rememberedPerson } from '../core/view-history';
  import { focusControl, remoteKey } from '../core/remote';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { href, itemHref, personHref, type Location } from '../core/navigation';
  import { defaultTypes, loadTypes, saveTypes, search, type Types, type Methods, type Source } from '../core/search';
  import { client, newClient, saveSettings, item, credit, scope } from '../core/client';
  import type { SearchCapabilities } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import type { Item, Library, PersonCredit } from '../core/models';
  import People from './People.svelte';
  import Portrait from './Portrait.svelte';
  import PlayerIcon from './PlayerIcon.svelte';
  import Icon from './Icon.svelte';
  import PosterCard from './PosterCard.svelte';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { IncrementalPages } from '../core/pagination';
  import LoadMore from './LoadMore.svelte';
  import Waiting from './Waiting.svelte';
  import { OwnedReads } from '../core/owned-reads';

  let { location: route, libraries, capabilities, operation, refreshVersion = 0, onReadComplete, onRetry, onBack }: { location: Location; libraries: Library[]; capabilities: SearchCapabilities; operation: MetadataOperation; refreshVersion?: number; onReadComplete: (error?: string) => void; onRetry: () => void; onBack: () => void } = $props();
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
  let modeGroup = $state<HTMLDivElement>();
  let settingsButton: HTMLButtonElement;
  let submitted: string | undefined;
  export function dismissSettings() {
    if (!options) return false;
    options = false;
    settingsButton.focus();
    return true;
  }
  function queryKey(event: KeyboardEvent) {
    const key = remoteKey(event);
    if (key === 'ArrowDown') {
      const selected = modeGroup?.querySelector<HTMLElement>('[aria-pressed="true"]');
      if (selected) { event.preventDefault(); focusControl(selected); }
      return;
    }
    if (!['Enter', 'Select'].includes(key)) return;
    event.preventDefault();
    if (event.repeat) return;
    if (!location.query.trim() && !location.person) { focusControl(settingsButton); return; }
    submitted = location.query;
    if (resultsVisible) focusResult();
  }
  function focusResult() {
    if (submitted === location.query && document.activeElement === input) {
      const result = document.querySelector<HTMLElement>('[data-view="People"] a, [aria-label="Search results"] a');
      if (result) focusControl(result);
    }
    submitted = undefined;
  }
  const modes = ['All', 'Titles', 'People'] as const;
  const person = $derived(location.person && (rememberedPerson(location.person.id) ?? location.person));
  const hasQuery = $derived(!!location.query.trim() || !!person);
  const ordinary = $derived(!person && location.mode !== 'People');
  function empty<T>() {
    return { entries: [] as T[], more: false, loading: false, error: '', load: async () => {} };
  }
  let titles = $state(empty<Item>());
  let people = $state(empty<PersonCredit>());
  let peopleError = $state('');
  let searching = $state(false);
  let error = $state('');
  let searchStatus = $state('');
  const resultsVisible = $derived(!searching && hasQuery && location.query === settled);
  const searchLabel = $derived(location.library.id === 'all' ? 'Search all libraries' : `Search ${location.library.title}`);
  const maximumQueryLength = $derived(capabilities?.maximum_query_length ?? 160);
  const typeLabels: Record<string, string> = { Movie: 'Movies', Series: 'Shows', Episode: 'Episodes' };
  const methodLabels: Record<string, string> = { title_only: 'Title only', text: 'Text (titles and metadata)', fuzzy: 'Fuzzy titles', semantic: 'Semantic' };
  const methodKeys: Record<string, keyof Methods> = { title_only: 'titleOnly', text: 'text', fuzzy: 'fuzzy', semantic: 'semantic' };
  const sourceLabels: Record<string, string> = { all: 'All catalogs', jellyfin: 'Jellyfin' };
  let searchGeneration = 0;
  let lastRefresh = -1;
  let searchClient: Awaited<ReturnType<typeof client>> | undefined;

  onMount(() => {
    input.focus();
    const budget = operation;
    void loadTypes(budget).then(value => { budget.check(); if (!active) return; savedTypes = value; if (!route.types && revision === 0) navigate({ types: value }, true); }).catch(cause => { if (active && budget.active() && !(cause instanceof MetadataCancelled)) error = 'Could not load search settings.'; });
  });
  onDestroy(() => { active = false; searchGeneration++; searchClient?.cancel_all(); });
  afterNavigate(navigation => {
    if (navigation.type === 'link' && navigation.to?.url.pathname === '/search') input?.focus();
  });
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
    const filter = location.person;
    const showTitles = location.mode !== 'People' || !!filter;
    const showPeople = location.mode !== 'Titles' && !filter;
    const context = scope(library.id, sourceId);
    titles = empty<Item>(); people = empty<PersonCredit>(); searching = hasQuery; error = ''; peopleError = ''; searchStatus = '';
    const budget = operation;
    const pagers: { cancel(): void }[] = [];
    let owned: Awaited<ReturnType<typeof client>> | undefined;
    let reads: OwnedReads | undefined;
    const isCurrent = () => active && current === searchGeneration && budget.active();
    if (href(location) !== href(route)) return;
    async function populate<T extends { id: string }>(pager: IncrementalPages<T>, state: ReturnType<typeof empty<T>>, key: string) {
      pagers.push(pager);
      const snapshot = savedPages<T>(key, viewKey);
      if (snapshot) {
        pager.restore(snapshot);
        if (snapshot.status) searchStatus = snapshot.status;
      } else {
        await pager.load(new MetadataOperation(isCurrent, { timeoutMs: budget.deadline - budget.now() }));
      }
      function publish() {
        if (!isCurrent()) return;
        state.entries = pager.entries;
        state.more = pager.more;
        savePages(key, { ...pager.snapshot(), status: key === viewKey ? searchStatus : undefined });
      }
      publish();
      state.load = async () => {
        if (!isCurrent() || pager.loading || !pager.more) return;
        state.loading = true; state.error = '';
        try { await pager.load(); publish(); }
        catch (cause) { if (isCurrent() && !(cause instanceof MetadataCancelled)) state.error = 'Could not load more results.'; }
        finally { if (isCurrent()) { state.loading = false; state.more = pager.more; } }
      };
    }
    const timer = setTimeout(async () => {
      try {
        budget.check();
        if (query.trim() || filter) {
          owned = await budget.read(newClient);
          if (!isCurrent()) { owned.free(); return; }
          searchClient = owned;
          reads = new OwnedReads(owned);
          const transport = { search: (request: Parameters<NonNullable<typeof owned>['search']>[0]) => reads!.read(() => owned!.search(request)) };
          const [titleRead, peopleRead] = await Promise.allSettled([
            showTitles && populate(new IncrementalPages<Item>(async page => {
              if (filter) {
                const response = await reads!.read(() => owned!.list_person_titles(filter.id, query.trim(), page, context));
                if (!isCurrent()) throw new MetadataCancelled();
                return { entries: response.items.map(item), next_page_token: response.next_page_token };
              }
              const response = await search(query, library, selectedTypes, selectedMethods, source, transport, isCurrent, sourceId, new MetadataOperation(isCurrent), page);
              if (isCurrent() && response.degradation) searchStatus = 'Search by meaning is unavailable for some or all results.';
              return response;
            }, isCurrent), titles, viewKey),
            showPeople && populate(new IncrementalPages<PersonCredit>(async page => {
              const response = await reads!.read(() => owned!.search_people(query.trim(), page, context));
              return { entries: response.credits.map(credit), next_page_token: response.next_page_token };
            }, isCurrent), people, `people:${viewKey}`)
          ]);
          if (!isCurrent()) return;
          if (titleRead.status === 'rejected') error = 'Could not complete the search.';
          if (peopleRead.status === 'rejected') peopleError = 'Could not search people.';
        }
        budget.check();
        if (isCurrent()) {
          settled = query;
          searching = false;
          onReadComplete(error || peopleError);
          await tick();
          if (isCurrent()) { viewReady(viewKey); focusResult(); }
        }
      } catch (cause) { if (active && current === searchGeneration && budget.active() && !(cause instanceof MetadataCancelled)) { error = 'Could not complete the search.'; searching = false; onReadComplete(error); } }
    }, !query.trim() || savedPages(viewKey) ? 0 : Math.max(0, Math.min(350, budget.deadline - budget.now())));
    return () => { clearTimeout(timer); searchGeneration++; pagers.forEach(pager => pager.cancel()); reads?.dispose(); if (searchClient === owned) searchClient = undefined; };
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

<button class="back" onclick={onBack}><PlayerIcon name="back" size={23}/>Back</button>
<h1>Search</h1>
<div class="search-toolbar" aria-busy={pending !== null || searching}>
  <div class="query">
    <div class="field">
      <PlayerIcon name="search" size={25}/>
      {#if person}
        <button class="chip" aria-label={`Remove ${person.name} filter`} onclick={() => { navigate({ person: undefined, query: '' }); input.focus(); }}>
          <Portrait {person}/><span>{person.name}</span><Icon name="close" size={16}/>
        </button>
      {/if}
      <input data-entry bind:this={input} type="search" aria-label={person ? `Filter titles for ${person.name}` : searchLabel} placeholder={person ? 'Filter titles' : location.mode === 'People' ? 'Search people' : location.mode === 'Titles' ? 'Search titles' : 'Titles or people'} maxlength={maximumQueryLength} enterkeyhint="search" value={location.query} onkeydown={queryKey} oninput={(event) => updateQuery(event.currentTarget.value)} />
      {#if location.query}<button class="icon-button" aria-label="Clear search" title="Clear search" onclick={() => { updateQuery(''); settled = ''; input.focus(); }}><Icon name="close" size={20}/></button>{/if}
    </div>
    <button bind:this={settingsButton} class="settings" aria-label="Search settings" title="Search settings" aria-expanded={options} aria-controls={options ? 'search-settings' : undefined} onclick={() => options = !options}>
      <Icon name="filter" /><span>Search settings</span>
    </button>
  </div>
  {#if !person}
    <div bind:this={modeGroup} class="modes" role="group" aria-label="Search for">
      {#each modes as mode}
        <button aria-pressed={location.mode === mode} onclick={() => navigate({ mode })}>{mode}</button>
      {/each}
    </div>
  {/if}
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
        {#if ordinary && capabilities.sources.length > 1}<label>Catalog
          <select id="catalog-source" value={location.source} onchange={(event) => navigate({ source: event.currentTarget.value as Source })}>{#each capabilities?.sources ?? [] as source}<option value={source}>{sourceLabels[source] ?? source}</option>{/each}</select>
        </label>{/if}
      </div>
      {#if ordinary}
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
      {/if}
      <button class="primary" onclick={dismissSettings}>Done</button>
    </section>
  {/if}
</div>
<div aria-live="polite" aria-atomic="true" class="result-status">
  {#if error || peopleError}<span role="alert"><PlayerIcon name="close" size={20}/>{[error, peopleError].filter(Boolean).join(' ')}</span><button onclick={onRetry}>Retry search</button>
  {:else if !hasQuery}Enter {location.mode === 'People' ? 'a name' : location.mode === 'Titles' ? 'a title' : 'a name or title'}.
  {:else if searching || location.query !== settled}Searching…
  {:else if !people.entries.length && !titles.entries.length && !titles.more && !people.more}{location.library.id === 'all' ? 'No matches.' : `No matches in ${location.library.title}.`} Try another search.
  {:else}<span class="sr-only">{titles.entries.length + people.entries.length} loaded in {location.library.title}</span>{/if}
</div>
{#if !searching && !error && location.query.trim() && searchStatus}<p role="status" class="muted">{searchStatus}</p>{/if}
{#if searching && !error}<Waiting shape="grid" label="" />{/if}
{#if resultsVisible}
  {#if people.entries.length}
    <People title="People" people={people.entries} personLink={person => personHref(location, person)} />
  {/if}
  {#if people.entries.length || people.more || people.error}
    <LoadMore more={people.more} loading={people.loading} error={people.error} load={people.load} label="Load more people" />
  {/if}
  {#if titles.entries.length}
    <h2>Titles{titles.more ? '' : ` · ${titles.entries.length}`}</h2>
    <div class="grid" aria-label="Search results">{#each titles.entries as result (result.id)}<PosterCard item={result} href={itemHref(location, result)} />{/each}</div>
  {/if}
  <LoadMore more={titles.more} loading={titles.loading} error={titles.error} load={titles.load} />
{/if}

<style>
  .back { background: transparent; border: none; margin: -.5rem 0 .5rem -.75rem; }
  h1 { font-size: clamp(1.75rem, 4vw, 3rem); }
  .search-toolbar { margin-top: 1.5rem; }
  .query { display: flex; gap: .75rem; }
  .field { display: flex; align-items: center; flex-wrap: wrap; gap: .625rem; position: relative; flex: 1; min-width: 0; background: #141417; border-radius: .625rem; padding: .5rem 1rem; }
  .field input[type='search'] { flex: 1 1 9rem; min-height: 48px; background: transparent; border: none; color: var(--text); padding: .5rem 3rem .5rem .25rem; font-size: 1.125rem; }
  .field input::-webkit-search-cancel-button { display: none; }
  .field .icon-button { position: absolute; right: .25rem; bottom: .625rem; background: transparent; }
  .chip { --portrait: 32px; max-width: calc(100% - 36px); background: #293242; color: #e3edff; border-radius: 2rem; padding: .5rem .875rem; }
  .chip span { min-width: 0; }
  .settings { align-self: start; min-height: 64px; }
  .modes { display: flex; gap: .625rem; flex-wrap: wrap; margin-top: .875rem; }
  .modes button { min-height: 48px; color: var(--soft); }
  .modes button[aria-pressed='true'] { color: var(--you); background: var(--dots); text-shadow: var(--halo); }
  .settings[aria-expanded='true'] { border-color: var(--you); }
  .result-status { display: flex; flex-wrap: wrap; align-items: center; gap: 1rem; color: var(--muted); margin: 1rem 0; font-size: .9375rem; }
  [role="alert"] { display: flex; align-items: center; gap: .5rem; color: var(--problem); }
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
    .modes button { padding-inline: .75rem; }
    .settings span { display: none; }
    .field input[type='search'] { font-size: 1rem; }
    .settings-panel { padding: 1rem; }
  }
</style>
