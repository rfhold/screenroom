<script lang="ts">
  import { observeOperation } from '../core/telemetry';
  import { page } from '$app/state';
  import { afterNavigate, beforeNavigate, goto } from '$app/navigation';
  import { onDestroy, onMount, tick, type Snippet } from 'svelte';
  import Settings from './Settings.svelte';
  import { connect, manage, type Account } from '../core/account';
  import type { Client, ClientFailure } from '../../../../../target/client-core/wasm/screenroom_client_core';
  let { account, expired }: { account: Account; expired: () => void } = $props();
  const admin = $derived(!!account.view.me?.admin);
  let player = $state<ReturnType<typeof PlaybackScreen>>();
  let stopped = $state('');
  onMount(() => {
    if (!account) return;
    let request: Client | undefined;
    let pending = false;
    let epoch = 0;
    let lastRead = Date.now();
    async function pulse() {
      if (!account || pending || document.hidden) return;
      const id = epoch;
      pending = true;
      try {
        request = await newClient(4500);
        if (id !== epoch || document.hidden) return;
        if (Date.now() - lastRead > 25000) {
          const original = account;
          const view = await manage(request, 'view');
          if (id !== epoch || document.hidden) return;
          if (account === original) account.update(view);
          lastRead = Date.now();
          await tick();
          if (id !== epoch || document.hidden) return;
        }
        const { command } = await connect(request, 'pulse', {
          name: `Web browser · ${account.view.device_id.slice(0, 6)}`, state: 'idle', ...player?.report()
        });
        if (!command || document.hidden || id !== epoch) return;
        if (command.operation === 'play' && command.item_id) {
          if (playing && location.title?.id === command.item_id) { player?.control('resume', 0); return; }
          const destination = `/play/${encodeURIComponent(command.item_id)}?source_id=&library=all`;
          grantPlayback(destination);
          await goto(destination, { replace: playing });
        } else if (command.session_id && command.session_id === player?.report()?.session_id) {
          if (command.operation === 'stop') stopped = command.message || 'Playback stopped remotely.';
          player?.control(command.operation, command.position_ms);
        }
      } catch (failure) {
        if (epoch === id && (failure as ClientFailure).grpc_code === 16) expired?.();
      } finally {
        request?.free();
        request = undefined;
        pending = false;
      }
    }
    function cancel() { epoch++; request?.cancel_all(); }
    function visibility() {
      if (document.hidden) cancel();
      else { lastRead = 0; void pulse(); }
    }
    const interval = setInterval(pulse, 5000);
    document.addEventListener('visibilitychange', visibility);
    void pulse();
    return () => { cancel(); clearInterval(interval); document.removeEventListener('visibilitychange', visibility); };
  });
  import { categories } from '../core/navigation';
  import { rememberView, restoreView, returning, viewReady, clearViews, invalidatePages, savePages, savedPages, visiblePages } from '../core/view-history';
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
  import { href, itemHref, personHref, libraryHref, readLocation, loadRoute, grantPlayback, consumePlayback, retainPlaybackIntent, clearPlaybackIntent, safeReturn, type Location } from '../core/navigation';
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
  let launch: Location | undefined;
  let advanced = $state(false);
  let watchBusy = $state(false);
  let watchSent = $state(false);
  let watchPartial = false;
  let watchId = $state('');
  let watchScope = $state<ReturnType<typeof scope>>();
  let watchMessage = $state('');
  let watchSuccess = $state<boolean>();
  const seasonDepths = new Map<string, number>();
  let seasonView: { key: string; season: string } | undefined;
  let selectingEpisode = $state(false);
  let row = $state<HTMLDivElement>();
  let frameWidth = $state(0);
  let rowOffset = $state(0);
  let rowWidth = $state(0);
  $effect(() => {
    if (items.length && row && frameWidth) {
      rowWidth = row.scrollWidth;
      rowOffset = row.scrollLeft;
    }
  });
  function moveRow(direction: number) {
    row?.scrollBy({ left: direction * frameWidth * .8, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' });
  }
  let watchRequest = 0;
  function resetWatch() {
    watchRequest++;
    watchBusy = false;
    watchSent = false;
    watchPartial = false;
    watchMessage = '';
    watchSuccess = undefined;
  }
  async function onWatch(target: Item, watched: boolean) {
    if (watchBusy || selectingEpisode) return;
    const request = ++watchRequest;
    const context = scope(location.library.id, location.sourceId);
    const bulk = target.kind === 'Series' || target.kind === 'Season';
    watchBusy = true;
    watchPartial = false;
    watchId = target.id;
    watchScope = context;
    watchMessage = '';
    watchSuccess = undefined;
    let sent = false;
    try {
      const c = await client();
      if (request !== watchRequest) return;
      const plan = await c.watch_plan(target.id, context, undefined);
      if (request !== watchRequest) return;
      if (!plan.count) { watchMessage = 'No playable items to update.'; return; }
      if ((bulk || plan.count > 1) && !confirm(`Mark ${plan.count} ${plan.count === 1 ? 'episode' : 'episodes'} of ${target.title} as ${watched ? 'watched' : 'unwatched'}? This may reset playback progress.`)) {
        watchMessage = '';
        return;
      }
      watchSent = sent = true;
      const result = await c.set_watched(target.id, context, watched, plan.token, undefined);
      if (request !== watchRequest) return;
      watchPartial = result.failed > 0 || result.updated !== plan.count;
      if (!watchPartial) watchSuccess = watched;
      watchMessage = watchPartial ? `Updated ${result.updated} of ${plan.count}. ${result.failed} failed. Check before retrying.` : watched ? 'Marked watched' : 'Marked unwatched';
    } catch {
      if (request === watchRequest) watchMessage = sent
        ? 'Update unconfirmed. Check before retrying.'
        : 'Could not check watched status. Try again.';
    } finally {
      if (sent) {
        invalidatePages();
        homeScope = undefined;
        records.clear();
        void client().then(c => c.invalidate_reads());
      }
      if (request === watchRequest) {
        watchSent = false;
        watchBusy = false;
        if (sent) version++;
      }
    }
  }
  const current = $derived(location.path.at(-1));
  const seasonReturn = $derived((page.state as { seasonReturn?: string }).seasonReturn);
  const currentScope = $derived(scope(location.library.id, location.sourceId));
  const watchHere = $derived(watchScope?.source_id === currentScope.source_id && watchScope.library_id === currentScope.library_id
    && (watchId === current?.id || watchId === location.title?.id));
  const loadingShape = $derived(page.url.pathname === '/' ? 'shelves' : /^\/(titles|play)\//.test(page.url.pathname) ? 'detail'
    : page.url.pathname === '/libraries' && !page.url.searchParams.has('kind') ? 'rows' : 'grid');
  const routeURL = $derived(page.url.origin + page.url.pathname + page.url.search);
  const loadFailure = $derived(page.url.pathname === '/' ? 'Unable to load Screenroom'
    : page.url.pathname === '/search' ? 'Unable to open Search'
    : page.url.pathname.startsWith('/play/') || page.url.pathname.startsWith('/titles/') ? 'Unable to open this title'
    : 'Unable to load libraries');
  afterNavigate(navigation => {
    if (navigation.shallow || !navigation.from?.url || navigation.from.url.href === navigation.to?.url.href) return;
    if (navigation.type === 'popstate') depth = Math.max(0, depth + navigation.delta);
    else if (navigation.type === 'link' || seasonReturn === navigation.from.url.pathname + navigation.from.url.search || (navigation.to?.url.pathname.startsWith('/play/') && !navigation.from.url.pathname.startsWith('/play/')) || (page.state as { filter?: boolean }).filter) depth++;
  });
  beforeNavigate(navigation => {
    if (navigation.to?.url.pathname === '/signin' && navigation.to.url.hash.startsWith('#pair=')) return;
    if (!navigation.shallow && navigation.to?.url.href !== navigation.from?.url.href) {
      retainPlaybackIntent(navigation.to ? navigation.to.url.pathname + navigation.to.url.search : '');
      if (navigation.from) rememberView(navigation.from.url.pathname + navigation.from.url.search);
      if (navigation.to) {
        const destination = navigation.to.url.pathname + navigation.to.url.search;
        restoreView(destination, navigation.type === 'popstate' || destination === returningTo, keyboard);
      }
      returningTo = '';
      playing = false;
      if (!watchSent && !watchPartial) resetWatch();
      const destination = navigation.to && navigation.to.url.pathname + navigation.to.url.search;
      selectingEpisode = ready && location.screen === 'browse' && current?.kind === 'Season'
        && (destination === href(location, { title: undefined }) || destination === seasonReturn
          || items.some(entry => entry.kind === 'Episode' && entry.parent === current?.id && itemHref(location, entry) === destination));
      if (navigation.to && (navigation.to.url.pathname !== navigation.from?.url.pathname || navigation.to.url.pathname === '/libraries')) {
        if (matchMedia('(max-width: 44rem)').matches) expanded = false;
        status = '';
        if (!selectingEpisode) { ready = false; location = readLocation(navigation.to.url); }
        const from = page.url.href;
        // Without this a navigation that is dropped would leave the page loading for good.
        void navigation.complete.catch(() => {
          if (page.url.href === from) {
            selectingEpisode = false;
            if (!ready) version++;
          }
        });
      }
    }
  });
  onMount(() => registerPlayback(() => {
    resetWatch();
    seasonDepths.clear();
    launch = undefined;
    clearViews();
    clearPlaybackIntent();
    records.clear();
    homeScope = undefined;
  }));
  function play(fromStart = false, target = location.title, advance = false) {
    if (!target || selectingEpisode || watchBusy) return;
    beginning = fromStart;
    advanced = advance;
    launch = { ...location, title: target, screen: 'play' };
    const query = new URLSearchParams();
    if (location.sourceId) query.set('source_id', location.sourceId);
    if (location.library.id !== 'all') query.set('library', location.library.id);
    query.set('return', advance ? itemHref({ ...location, screen: 'browse' }, target) : page.url.pathname + page.url.search);
    const destination = `/play/${encodeURIComponent(target.id)}?${query}`;
    grantPlayback(destination);
    void goto(destination, { replace: advance });
  }
  function closePlayer() {
    playing = false;
    const fallback = href(location, { screen: 'browse' });
    returningTo = safeReturn(page.url.searchParams.get('return'), fallback);
    if (depth > 0 && !advanced) history.back();
    else void goto(returningTo, { replace: true });
  }
  function chooseEpisode(entry: Item) {
    if (entry.id === location.title?.id && !selectingEpisode) { back(); return; }
    const replace = !!seasonReturn || !!location.title;
    void goto(itemHref(location, entry), {
      replace, reset: false,
      state: { seasonReturn: replace ? seasonReturn : page.url.pathname + page.url.search },
    });
  }
  function back() {
    if (location.title?.kind === 'Episode' && !playing) {
      if (seasonReturn) history.back();
      else void goto(href(location, { screen: 'browse', title: undefined }), { replace: true });
      return;
    }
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
    const dialog = Array.from(document.querySelectorAll<HTMLDialogElement>('dialog[open]')).at(-1);
    const active = document.activeElement;
    if (key === 'Back') {
      event.preventDefault();
      if (event.repeat) return;
      if (dialog) {
        if (dialog.hasAttribute('data-sheet')) dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
        else history.back();
        return;
      }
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
    if (url.pathname === '/maintenance' || url.pathname === '/settings') {
      generation++;
      cancelPages();
      location = readLocation(url, []);
      error = '';
      refreshing = false;
      ready = true;
      void tick().then(() => { if (url.href === activeURL) viewReady(url.pathname + url.search); });
      return;
    }
    const current = ++generation;
    cancelPages();
    more = false; loadingMore = false; pageError = '';
    const intent = launch;
    launch = undefined;
    if (arriving && intent && consumePlayback(url.pathname + url.search)) {
      location = intent;
      homeScope = undefined;
      invalidatePages();
      error = '';
      ready = true;
      playing = true;
      return;
    }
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
      const viewKey = url.pathname + url.search;
      const restoringHome = homeScope?.library_id === '' && homeScope.source_id === sourceId && returning(viewKey);
      const inlineSeason = selectingEpisode && !refreshing && !watchBusy && location.path.at(-1)?.kind === 'Season'
        ? location : undefined;
      const [availableRecords, capabilities, route, home] = await operation.read(() => Promise.all([
        collectPages(async page => { const response = await c.list_libraries(sourceId, page); return { entries: response.libraries, next_page_token: response.next_page_token }; }, undefined, entry => entry.id, operation),
        operation.read(() => c.get_search_capabilities()),
        loadRoute(url, prefs, operation, inlineSeason),
        url.pathname === '/' && readLocation(url, []).screen === 'home' && !restoringHome
          ? observeOperation('home', traceParent => operation.read(() => c.get_home(scope('all', sourceId), traceParent)))
          : undefined,
      ]));
      const available = [{ id: 'all', title: 'All libraries' }, ...availableRecords];
      operation.check();
      if (current !== generation) return;
      configure(available, capabilities);
      const next = readLocation(route.url, route.selected);
      operation.check();
      if (current !== generation) return;
      const context = scope(next.library.id, next.sourceId);
      const sameHome = homeScope?.library_id === context.library_id && homeScope.source_id === context.source_id;
      if (next.screen === 'play') homeScope = undefined;
      let rows: typeof homeRows = [];
      let list: Item[] = [];
      if (next.notFound) {
        selectingEpisode = false;
        location = next;
        ready = true;
        await tick();
        if (current === generation) viewReady(url.pathname + url.search);
        return;
      }
      const detail = next.title ?? next.path.at(-1);
      const credits = detail ? allCredits(detail.id, context, operation).catch(cause => {
        operation.stop(cause);
        return [];
      }) : [];
      if (next.title) {
        // Continue watching supplies progress separately from the title record.
        if (sameHome && next.screen !== 'play') {
          const resume = homeRows.find(row => row.id === 'continue-watching')?.items.find(entry => entry.id === next.title?.id);
          next.title.progress ??= resume?.progress;
        }
      }
      if (next.screen === 'home') {
        if (restoringHome && sameHome) {
          rows = homeRows;
        } else {
          const response = home ?? await observeOperation('home', traceParent => operation.read(() => c.get_home(context, traceParent)));
          operation.check();
          rows = response.map(row => ({ id: row.id, title: row.title, readError: row.read_error ? progressError(row.read_error) : '', items: row.items.map(record => { operation.check(); return item(record); }) }));
        }
      } else if ((next.screen === 'browse' && !next.title && (next.category || next.library.id !== 'all' || next.path.length)) || next.title?.kind === 'Episode') {
        const owned = await operation.read(newClient);
        if (current !== generation) { owned.free(); return; }
        const reads = new OwnedReads(owned);
        const isCurrent = () => current === generation && operation.active() && !operation.stopped;
        const pages = new IncrementalPages(async page => {
          const response = await observeOperation('catalog', traceParent => reads.read(() => next.path.length ? owned.list_children(next.path.at(-1)!.id, page, context, traceParent) : owned.list_library_items(context, page, traceParent)));
          return { entries: response.items, next_page_token: response.next_page_token };
        }, isCurrent);
        const parent = next.path.at(-1);
        const seasonKey = parent?.kind === 'Season' ? JSON.stringify([context.source_id, context.library_id, parent.id]) : undefined;
        const depth = seasonKey ? seasonDepths.get(seasonKey) ?? 1 : 1;
        function saveCatalog() {
          const value = pages.snapshot();
          savePages(viewKey, value);
          if (seasonKey) {
            seasonView = { key: viewKey, season: seasonKey };
            seasonDepths.delete(seasonKey);
            seasonDepths.set(seasonKey, value.seen.length);
            if (seasonDepths.size > 32) seasonDepths.delete(seasonDepths.keys().next().value!);
          }
        }
        const visible = inlineSeason && seasonView && seasonView.season === seasonKey && next.title?.kind === 'Episode'
          ? visiblePages<Parameters<typeof item>[0]>(seasonView.key) : undefined;
        const snapshot = refreshing ? undefined : visible?.entries.some(entry => entry.id === next.title?.id)
          ? visible : savedPages<Parameters<typeof item>[0]>(viewKey);
        const episode = next.title?.kind === 'Episode' ? next.title : undefined;
        if (snapshot) {
          pages.restore(snapshot);
          if (episode) {
            pages.entries = pages.entries.map(entry => entry.id === episode.id
              ? { ...entry, watched: episode.watched ?? null, progress_percent: episode.progress ?? null }
              : entry);
          }
        }
        let disposed = false;
        cancelPages = () => { if (disposed) return; disposed = true; pages.cancel(); reads.dispose(); };
        const display = () => pages.entries.map(entry => snapshot && episode?.id === entry.id ? episode : item(entry))
          .filter(record => (next.path.length || !record.parent) && (!next.category || next.category === record.kind));
        loadMore = async () => {
          if (!isCurrent() || pages.loading || !pages.more) return;
          loadingMore = true; pageError = '';
          try { await pages.load(); if (isCurrent()) { items = display(); saveCatalog(); } }
          catch (cause) { if (isCurrent() && !(cause instanceof MetadataCancelled)) pageError = 'Could not load more titles.'; }
          finally { if (isCurrent()) { loadingMore = false; more = pages.more; } }
        };
        let loaded = snapshot?.seen.length ?? 0;
        while (pages.more && (loaded < depth || (next.title?.kind === 'Episode' && !pages.entries.some(entry => entry.id === next.title?.id)))) {
          operation.check();
          await pages.load(operation);
          loaded++;
        }
        operation.check();
        saveCatalog();
        more = pages.more;
        list = parent && !more && loaded === 1
          ? numberedChildren(parent, display()) : display();
        if (next.title && !list.some(entry => entry.id === next.title?.id)) list.push(next.title);
      }
      if (detail) {
        const people = await credits;
        operation.check();
        detail.cast = people.filter(person => person.department.toLowerCase() === 'cast').map(credit);
        detail.crew = people.filter(person => person.department.toLowerCase() !== 'cast').map(credit);
      }
      if (prefs.scope?.source_id !== context.source_id || prefs.scope.library_id !== context.library_id)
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
      const inline = selectingEpisode;
      selectingEpisode = false;
      items = list; location = next; ready = true;
      if (next.screen === 'play' && arriving) {
        advanced = false;
        playing = consumePlayback(url.pathname + url.search);
        if (!playing) beginning = false;
      }
      await tick();
      if (current === generation && next.screen !== 'search') {
        const restore = returning(url.pathname + url.search);
        viewReady(url.pathname + url.search);
        if (arriving && !restore && next.title?.kind === 'Episode' && !playing) {
          const active = document.activeElement;
          if (inline && keyboard && active instanceof HTMLElement && active.matches('.episodes .card')) {
            active.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
          } else {
            const selected = shell.querySelector<HTMLElement>('.episode-detail [data-entry]');
            selected?.focus({ preventScroll: true });
            if (!inline) selected?.scrollIntoView({ block: 'center', behavior: 'instant' });
            shell.querySelector('.episodes .card[aria-current]')?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
          }
        }
      }
      if (refreshing && (next.title || next.screen !== 'search' || (!next.query.trim() && !next.person))) completeRefresh();
    } catch (cause) {
      if (current !== generation || cause instanceof MetadataCancelled) return;
      operation.stop(cause instanceof Error ? cause : new Error(String(cause)));
      error = 'Try again to reload this page.';
      selectingEpisode = false;
      ready = true;
      refreshing = false;
      status = '';
      await tick();
      if (current === generation) viewReady(url.pathname + url.search);
    }
  }
  function refresh() {
    if (!watchSent) resetWatch();
    homeScope = undefined;
    clearViews();
    if (location.screen === 'maintenance') return;
    if (location.screen === 'settings') { void client().then(c => c.invalidate_reads()); version++; return; }
    playing = false; refreshing = true; status = 'Refreshing…'; version++;
  }
  function completeRefresh(cause?: string) { if (!refreshing) return; status = cause ? '' : 'Refreshed from server.'; refreshing = false; }
  onDestroy(() => { generation++; resetWatch(); metadataOperation?.cancel(); cancelPages(); });
</script>

{#snippet detail(target: Item, children?: Snippet)}
    <Detail item={target} personLink={person => personHref(location, person)} {account}
      {children} {onWatch} watchBusy={watchBusy || selectingEpisode} watchPending={watchHere && watchBusy}
      watchSuccess={watchHere && watchId === target.id ? watchSuccess : undefined}
      watchStatus={watchHere ? watchMessage : ''}
      onPlay={fromStart => {
        if (watchBusy || selectingEpisode) return;
        if (location.screen === 'play') { invalidatePages(); beginning = !!fromStart; playing = true; }
        else play(fromStart);
      }} />
{/snippet}

<svelte:head><title>{location.screen === 'maintenance' ? 'Libraries' : location.screen === 'settings' ? 'Settings' : location.category ? categories[location.category] : location.title?.title ?? (location.screen === 'search' ? 'Search' : location.screen === 'home' ? 'Home' : location.path.at(-1)?.title ?? (location.library.id === 'all' ? 'Libraries' : location.library.title))} · Screenroom</title></svelte:head>
<svelte:window onkeydown={keyDown} onpointerdown={() => { keyboard = false; }} onresize={revealSelection} />
<a class="skip-link" href="#main" onclick={event => { event.preventDefault(); document.getElementById('main')?.focus(); }}>Skip to content</a>
<div class="shell" bind:this={shell}>
   <Menu {location} {libraries} bind:expanded {refresh} {admin} {account} />
  <main id="main" tabindex="-1" class:detail-page={!!location.title}>
    {#if ready && !error && (location.title || current || location.notFound || (location.screen === 'browse' && location.library.id !== 'all'))}
      <Breadcrumbs {location} onBack={back} />
    {/if}
     {#if status}<p role="status" class="status">{status}</p>{/if}
     {#if stopped}<p role="alert">Playback stopped: {stopped} <button onclick={() => stopped = ''}>Dismiss</button></p>{/if}
     {#if watchMessage && (watchHere ? error : watchSent)}<p role="status" class="status">{watchMessage}</p>{/if}
     {#if $settingsWarning}<p role="status" class="settings-warning">{$settingsWarning}</p>{/if}
     {#if location.screen === 'maintenance' && admin}<Maintenance />
     {:else if location.screen === 'maintenance'}
       <h1>Libraries</h1>
       <a class="button" href="/libraries">Browse libraries</a>
       {#each account?.view.libraries ?? [] as library}
         <h2>{library.name}</h2><p>{library.status} · {library.last_sync || 'No sync recorded'}</p>
       {:else}<p>No libraries available.</p>{/each}
     {:else if location.screen === 'settings'}{#key version}<Settings {account} />{/key}
     {:else if error}<section role="alert" class="notice"><DotIcon name="warning" tone="#ff7a69" /><h1>{loadFailure}</h1><p>{error}</p><button class="primary" onclick={() => { ready = false; version++; }}><Icon name="refresh" />Retry</button></section>
     {:else if !ready}<Waiting shape={loadingShape} label="Loading Screenroom…" />
      {:else if location.notFound}<section class="notice"><DotIcon name="search" tone="#9599a2" /><h1>Not found</h1><p>{page.url.pathname.startsWith('/libraries/') ? 'This library is unavailable.' : 'This title is unavailable in the current library.'}</p><a class="button primary" data-entry href="/libraries">Browse libraries</a></section>
     {:else if playing && location.title}
       {#key location.title.id}
         <PlaybackScreen bind:this={player} autoplay={account?.view.effective?.autoplay !== 'off'} itemId={location.title.id} title={location.title.title} context={scope(location.library.id, location.sourceId)}
           hint={location.title} {beginning} {advanced} onClose={closePlayer} onNext={next => play(false, item(next), true)} />
       {/key}
    {:else if location.title && location.title.kind !== 'Episode'}
      {@render detail(location.title)}
      {#if location.screen === 'play'}<button onclick={closePlayer}>Back to details</button>{/if}
    {:else if location.screen === 'search'}
      {#if searchCapabilities && metadataOperation}<Search bind:this={search} {location} {libraries} capabilities={searchCapabilities} operation={metadataOperation} refreshVersion={version} onBack={back} onReadComplete={completeRefresh} onRetry={() => version++} />{/if}
    {:else}
       {#if current}
         <div class:episode-detail={location.title?.kind === 'Episode'} aria-busy={selectingEpisode}>
           {@render detail(location.title ?? current, catalog)}
         </div>
       {:else}
         <div class="page-header" class:sr-only={location.screen === 'home'}><h1>{location.screen === 'home' ? 'Home' : location.category ? categories[location.category] : location.library.id === 'all' ? 'Libraries' : location.library.title}</h1>
         </div>
       {/if}
      {#if location.screen === 'home'}
          {#if libraries.length <= 1 && !homeRows.some(row => row.items.length || row.readError)}
           <section class="notice"><DotIcon name="libraries" /><h2>Your library starts here</h2><p>No libraries are available.</p>{#if admin}<a class="button primary" data-entry href="/maintenance">Add server</a>{/if}</section>
         {:else if !homeRows.some(row => row.items.length || row.readError)}
           <p>No titles to show on Home. Browse your libraries to find a title.</p>
         {/if}
        <div class="rows">{#each homeRows as row (row.id || row.title)}
           {#if row.items.length || row.readError}
             <Shelf {row} {location} {refresh} />
           {/if}
        {/each}</div>
       {:else if location.library.id === 'all' && !location.path.length && !location.category}
         {#if libraries.length <= 1}<p>No libraries are available.</p>
         {:else}
           <ul class="library-list">
             {#each libraries.filter(library => library.id !== 'all') as library}
               <li><a class="dot-focus" data-entry href={libraryHref(library, location.sourceId)}>{library.title}<Icon name="right" size={20}/></a></li>
             {/each}
           </ul>
         {/if}
       {:else if !current}
         {@render catalog()}
       {/if}
    {/if}
   </main>
</div>

{#snippet catalog()}
         {#if current && items.length}
           {@const label = current.kind === 'Series' ? 'Seasons' : 'Episodes'}
           <header>
             <h2>{label}</h2>
             {#if rowWidth > frameWidth + 1}
               <div data-scroll-buttons>
                 <button class="icon-button" aria-label={`Previous ${label}`} aria-disabled={rowOffset <= 1} onclick={() => moveRow(-1)}><Icon name="left" /></button>
                 <button class="icon-button" aria-label={`More ${label}`} aria-disabled={rowOffset + frameWidth >= rowWidth - 1} onclick={() => moveRow(1)}><Icon name="right" /></button>
               </div>
             {/if}
           </header>
         {/if}
         {#if !items.length && !more}<p>No titles to show here.</p>{/if}
         {#if !items.length && more && location.category}<p>No {categories[location.category].toLowerCase()} in these results. Load more to continue.</p>{/if}
         {#if selectingEpisode}<p class="sr-only" role="status">Loading episode details…</p>{/if}
         <section data-view={current?.kind} aria-label="Catalog">
         <div class="catalog" class:grid={!current} class:poster-row={!!current} class:episodes={current?.kind === 'Season'}
           bind:this={row} bind:clientWidth={frameWidth} onscroll={event => rowOffset = event.currentTarget.scrollLeft} aria-busy={selectingEpisode}>
           {#if current?.kind === 'Season' && items.length}
             <a href={href(location, { screen: 'browse', title: undefined })} class="overview dot-focus"
               aria-current={!location.title ? 'page' : undefined}
               onclick={event => {
                 if (event.button || event.ctrlKey || event.shiftKey || event.altKey || event.metaKey) return;
                 event.preventDefault();
                 if (location.title && location.screen === 'browse') back();
                 else if (selectingEpisode || location.screen === 'play') void goto(href(location, { screen: 'browse', title: undefined }), { replace: true });
               }}>
               <span><Icon name="shows" size={34}/>Season overview</span>
               {current.title}
             </a>
           {/if}
           {#each items as item (item.id)}
             <PosterCard {item} selected={location.title?.id === item.id} href={itemHref(location, item)}
               onSelect={current?.kind === 'Season' && item.kind === 'Episode' ? () => chooseEpisode(item) : undefined}
               seasonContext={location.path.at(-1)?.kind === 'Season' && item.parent === location.path.at(-1)?.id} />
           {/each}
         </div>
         </section>
         <LoadMore {more} loading={loadingMore} error={pageError} load={loadMore} />
{/snippet}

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
  header { display: flex; align-items: center; justify-content: space-between; min-height: var(--button-height); margin-bottom: .5rem; }
  header h2 { margin: 0; }
  .poster-row { display: grid; grid-auto-flow: column; grid-auto-columns: var(--card); gap: var(--gap); overflow-x: auto; overscroll-behavior-x: contain; scrollbar-width: none; padding: .5rem; margin-inline: -.5rem; scroll-padding-inline: .5rem; }
  .episodes { grid-auto-columns: clamp(10rem, 28cqw, 17rem); }
  .overview { font-size: .9375rem; color: var(--soft); text-decoration: none; border-radius: 10px; }
  .overview span { display: grid; place-content: center; justify-items: center; gap: .5rem; aspect-ratio: 16 / 9; border-radius: 10px; background: var(--panel); color: var(--text); margin-bottom: 1rem; font-weight: 650; }
  .overview[aria-current] span { outline: 2px solid var(--you); outline-offset: 3px; }
  .episode-detail { margin-bottom: 2rem; }
  .episode-detail[aria-busy=true] :global(.detail-header) { opacity: .64; }
  .episode-detail[aria-busy=true] :global(.detail-header)::before {
    content: ''; position: absolute; inset: 0; pointer-events: none; border-radius: 10px;
    background: var(--unlit);
  }
  .episode-detail :global(.detail-header) { position: relative; }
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
