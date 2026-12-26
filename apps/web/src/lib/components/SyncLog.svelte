<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { OperatorSyncLog, OperatorSyncLogEntry, OperatorSyncRun } from '../core/sync';
  import { filterLog, mergeLog, clock, number, type LogFilter } from '../core/sync-view';
  import { operatorError } from '../core/operator-state';
  import Waiting from './Waiting.svelte';
  let { run, refreshed, read }: { run: OperatorSyncRun; refreshed: string; read: (after: string | null) => Promise<OperatorSyncLog> } = $props();
  const filters: { id: LogFilter; label: string }[] = [{ id: 'all', label: 'Everything' }, { id: 'warning', label: 'Problems' }, { id: 'error', label: 'Errors only' }];
  const levels = { info: 'Info', warning: 'Warning', error: 'Error' };
  // svelte-ignore state_referenced_locally
  let filter = $state<LogFilter>(run.problems ? 'warning' : 'all');
  let entries = $state.raw<OperatorSyncLogEntry[]>([]);
  let next = $state<string | null>(null);
  let loaded = $state(false);
  let loading = $state(false);
  let error = $state('');
  let active = true;
  let seen = '';
  const shown = $derived(filterLog(entries, filter));
  async function fetchPage(after: string | null) {
    const page = await read(after);
    if (!active) return false;
    if (after) { entries = [...entries, ...page.items]; next = page.next_after; return true; }
    const merged = loaded ? mergeLog(entries, page.items) : null;
    entries = merged ?? page.items;
    if (!merged) next = page.next_after;
    loaded = true;
    return true;
  }
  async function guarded(work: () => Promise<unknown>) {
    if (loading) return;
    loading = true;
    try { await work(); error = ''; }
    catch (cause) { if (active) error = operatorError(cause); }
    finally { loading = false; }
  }
  // Problems are rare, so look through several pages for them.
  async function older(wanted = shown.length + 1) {
    for (let pages = 0; active && next && pages < 10; pages++) {
      if (pages && shown.length >= wanted) return;
      if (!await fetchPage(next)) return;
    }
  }
  function choose(value: LogFilter) {
    filter = value;
    if (shown.length < 20) void guarded(() => older(20));
  }
  $effect(() => {
    if (seen === refreshed || (seen && run.finished_at && loaded && !error)) return;
    seen = refreshed;
    void guarded(async () => { await fetchPage(null); if (filter !== 'all' && shown.length < 20) await older(20); });
  });
  onDestroy(() => { active = false; });
</script>

<div class="log">
  <div class="filters" role="group" aria-label="Show in the log">
    {#each filters as option}<button aria-pressed={filter === option.id} onclick={() => choose(option.id)}>{option.label}</button>{/each}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if !loaded && !error}<Waiting shape="rows" label="Loading the log" />
  {:else if loaded && !shown.length && !loading}<p class="muted">{entries.length ? next ? `Nothing to show in the newest ${number(entries.length)} entries.` : 'No problems in this sync.' : 'Nothing is logged yet.'}</p>{/if}
  {#if shown.length}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard reading of a long list.) -->
    <div class="entries" role="region" tabindex="0" aria-label="Log entries">
      <ol>
        {#each shown as entry (entry.id)}
          <li class={entry.level}>
            <time datetime={entry.at}>{clock(entry.at)}</time>
            <span class="level-name">{levels[entry.level] ?? entry.level}</span>
            <span class="message">{#if entry.title}<strong>{entry.title}</strong>{/if}{entry.message}{#if entry.attempt && entry.attempt > 1 || entry.code}<small>{[entry.attempt && entry.attempt > 1 && `Attempt ${entry.attempt}`, entry.code].filter(Boolean).join(' · ')}</small>{/if}</span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}
  {#if next}<button class="more" aria-disabled={loading} onclick={() => guarded(() => older())}>{loading ? 'Loading…' : 'Older entries'}</button>{/if}
</div>

<style>
  .log { margin-top: 1rem; }
  .filters { display: flex; flex-wrap: wrap; gap: .5rem; margin-bottom: .75rem; }
  .filters button { background: transparent; color: var(--muted); }
  .filters button[aria-pressed='true'] { color: var(--you); border-color: rgb(250 245 235 / .5); }
  .filters button:focus-visible { background: linear-gradient(90deg, transparent, var(--raised) 75%), var(--dots), var(--raised); }
  ol { list-style: none; margin: 0; padding: 0; }
  .entries { border-radius: .625rem; scroll-margin-block: 5rem 1rem; }
  li { display: grid; grid-template-columns: 5.5rem 5.5rem minmax(0, 1fr); gap: .75rem; padding: .625rem .75rem; font-size: .9375rem; color: var(--soft); }
  li + li { border-top: 1px solid var(--border); }
  time, small, .muted { color: var(--muted); }
  time { font-variant-numeric: tabular-nums; }
  .level-name { display: flex; align-items: baseline; gap: .5rem; }
  .level-name::before { content: ''; width: 7px; height: 7px; border-radius: 50%; background: var(--system); }
  .warning .level-name { color: var(--partial); }
  .warning .level-name::before { height: 3px; width: 9px; border-radius: 0; translate: 0 -3px; background: var(--partial); }
  .error .level-name { color: var(--problem); }
  .error .level-name::before { width: 8px; height: 8px; border-radius: 0; rotate: 45deg; background: var(--problem); }
  .message { overflow-wrap: anywhere; }
  strong { display: block; font-weight: 500; color: var(--text); }
  small { display: block; font-size: .875rem; }
  [role='alert'] { color: var(--problem); }
  .more { margin-top: .75rem; }
  @media (max-width: 44rem) {
    li { grid-template-columns: auto 1fr; gap: .125rem .75rem; padding-inline: .25rem; }
    .message { grid-column: 1 / -1; }
  }
</style>
