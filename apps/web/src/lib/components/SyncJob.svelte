<script lang="ts">
  import { tick } from 'svelte';
  import type { OperatorSyncJob, OperatorSyncLog } from '../core/sync';
  import { ago, between, counted, due, moment, number, percent, phaseLabel, resultLabels, span } from '../core/sync-view';
  import { remoteKey } from '../core/remote';
  import Activity from './Activity.svelte';
  import DotText from './DotText.svelte';
  import RunMark from './RunMark.svelte';
  import SyncLog from './SyncLog.svelte';
  let { job, now, starting, error, start, readLog }: {
    job: OperatorSyncJob; now: string; starting: boolean; error: string; start: () => void;
    readLog: (run: string, after: string | null) => Promise<OperatorSyncLog>;
  } = $props();
  const id = $props.id();
  let looking = $state('');
  let opened = $state('');
  let runsElement = $state<HTMLElement>();
  const runs = $derived(job.current ? [job.current, ...job.history.filter(run => run.id !== job.current?.id)] : job.history);
  const shown = $derived(runs.find(run => run.id === (opened || looking)) ?? runs[0]);
  const last = $derived(job.history[0]);
  const progress = $derived(job.current ? percent(job.current.done, job.current.total) : null);
  const totals = $derived(job.libraries.reduce((sum, library) => ({
    titles: sum.titles + library.titles, posters: sum.posters + library.posters, missing: sum.missing + library.missing_posters
  }), { titles: 0, posters: 0, missing: 0 }));
  const running = $derived(job.state === 'running' || !!job.current);
  async function close() {
    const run = opened;
    opened = '';
    await tick();
    runsElement?.querySelector<HTMLElement>(`[data-run="${CSS.escape(run)}"]`)?.focus();
  }
  function keyDown(event: KeyboardEvent) {
    if (!opened || event.repeat || remoteKey(event) !== 'Back') return;
    event.preventDefault();
    void close();
  }
</script>

<section class="job" aria-labelledby={`${id}-name`}>
  <header>
    <div><h2 id={`${id}-name`}>{job.connection_name}</h2>{#if job.server_version}<p>Jellyfin {job.server_version}</p>{/if}</div>
    <button class="primary" data-entry aria-disabled={running || starting} onclick={() => { if (!running && !starting) start(); }}>{running ? 'Syncing' : starting ? 'Starting…' : 'Sync now'}</button>
  </header>
  {#if error}<p role="alert">{error}</p>{/if}
  <div class="overview">
    <div class="state">
      {#if job.current}
        <p class="headline"><Activity />{phaseLabel(job.current)}</p>
        {#if progress !== null}
          <div class="amount"><DotText text={`${progress}%`} /><span class="level" role="progressbar" aria-label="Sync progress" aria-valuenow={progress} aria-valuemin="0" aria-valuemax="100"><span style:width={`${progress}%`}></span></span></div>
          <p>{number(job.current.done ?? 0)} of {number(job.current.total ?? 0)} · started {ago(job.current.started_at, now)}</p>
        {:else}<p>{counted(job.current.titles, 'title')} read · started {ago(job.current.started_at, now)}</p>{/if}
      {:else if running}
        <p class="headline"><Activity />Syncing</p>
      {:else}
        <p class="headline">{#if last}<RunMark result={last.result} />{/if}{last ? resultLabels[last.result] : 'Not synced yet'}{#if last?.finished_at}<span class="muted">{ago(last.finished_at, now)}</span>{/if}</p>
        <p>{job.state === 'off' ? 'Automatic sync is off.' : `Next sync: ${due(job.next_run_at, now).toLowerCase()}. Runs every ${span(job.interval_seconds).replace(/^1 /, '')}.`}</p>
      {/if}
    </div>
    <dl>
      <div><dt>Titles</dt><dd><DotText text={number(totals.titles).replaceAll(',', ' ')} /></dd></div>
      <div class="saved"><dt>Posters saved</dt><dd><DotText text={number(totals.posters).replaceAll(',', ' ')} /></dd></div>
      <div class="missing"><dt>Posters missing</dt><dd><DotText text={number(totals.missing).replaceAll(',', ' ')} /></dd></div>
    </dl>
  </div>

  <!-- svelte-ignore a11y_no_static_element_interactions (Back closes the open log.) -->
  <div class="history" bind:this={runsElement} onkeydown={keyDown}>
    <h3>Recent syncs</h3>
    {#if runs.length}
      <ul>
        {#each runs as run (run.id)}
          <li><button class="icon-button" data-run={run.id} aria-expanded={opened === run.id} aria-controls={opened === run.id ? `${id}-log` : undefined}
            aria-label={`${resultLabels[run.result]}, ${moment(run.started_at)}`} title={`${resultLabels[run.result]}, ${moment(run.started_at)}`}
            onfocus={() => looking = run.id} onmouseenter={() => looking = run.id}
            onclick={() => opened = opened === run.id ? '' : run.id}><RunMark result={run.result} /></button></li>
        {/each}
      </ul>
      {#if shown}
        <div class="summary">
          <p><strong class={shown.result}>{resultLabels[shown.result]}</strong> {moment(shown.started_at)}{#if shown.finished_at}, took {span(between(shown.started_at, shown.finished_at))}{/if}{#if shown.trigger}, started {shown.trigger === 'manual' ? 'by hand' : 'automatically'}{/if}</p>
          <p>{counted(shown.titles, 'title')} · {counted(shown.artwork_saved, 'poster')} saved · {counted(shown.problems, 'problem')}</p>
          {#if shown.message}<p class="message">{shown.message}</p>{/if}
          {#if opened === shown.id}
            <div class="log-title" id={`${id}-log`}><h3>Log</h3><button onclick={close}>Close log</button></div>
            {#key shown.id}<SyncLog run={shown} refreshed={now} read={after => readLog(shown.id, after)} />{/key}
          {:else}<p class="hint">Select a sync to read its log.</p>{/if}
        </div>
      {/if}
    {:else}<p>No syncs yet.</p>{/if}
  </div>

  <h3>Libraries</h3>
  {#if job.libraries.length}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (Brings the list into view with arrow keys.) -->
    <div class="libraries" role="region" tabindex="0" aria-label={`Libraries on ${job.connection_name}`}>
      <ul>
        {#each job.libraries as library (library.id)}
          {@const saved = percent(library.posters, library.posters + library.missing_posters)}
          <li>
            <span class="name">{library.title}</span>
            <span class="count">{counted(library.titles, library.kind === 'collections' ? 'collection' : library.kind === 'television' ? 'show' : library.kind === 'movies' ? 'movie' : 'title')}</span>
            <span class="level" class:empty={saved === null}><span style:width={`${saved ?? 0}%`}></span></span>
            <span class="count">{counted(library.posters, 'poster')} saved</span>
            <span class="count" class:missing={library.missing_posters > 0}>{library.missing_posters ? `${number(library.missing_posters)} missing` : 'None missing'}</span>
          </li>
        {/each}
      </ul>
    </div>
  {:else}<p>Libraries appear here after the first sync.</p>{/if}
</section>

<style>
  .job { padding: clamp(1rem, 2vw, 1.5rem); background: var(--surface); border: 1px solid var(--border); border-radius: 1rem; }
  header, .log-title { display: flex; align-items: center; justify-content: space-between; gap: 1rem; }
  h2, p { margin: 0; }
  h3 { font-size: .9375rem; font-weight: 500; color: var(--muted); margin: 1.25rem 0 .25rem; }
  .log-title { margin-top: 1rem; }
  .log-title h3 { margin: 0; }
  p, dt, .muted { color: var(--muted); font-size: .9375rem; }
  header div { display: flex; flex-wrap: wrap; align-items: baseline; column-gap: .75rem; min-width: 0; }
  header button { min-width: 8rem; }
  .overview { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 1rem 3rem; margin-top: .75rem; padding: 1rem 0; border-block: 1px solid var(--border); }
  .headline { display: flex; align-items: center; flex-wrap: wrap; gap: .625rem; color: var(--text); font-size: 1.125rem; margin-bottom: .25rem; }
  .amount { display: flex; align-items: center; gap: 1.25rem; margin: .625rem 0; color: var(--system); }
  .amount .level { flex: 1; max-width: 26rem; --pitch: 6px; }
  .message { color: var(--soft); max-width: 65ch; }
  dl { display: flex; flex-wrap: wrap; gap: 1rem 2.25rem; margin: 0; }
  dd { margin: .375rem 0 0; }
  .saved dd { color: var(--system); }
  .missing dd { color: var(--partial); }
  ul { list-style: none; margin: 0; padding: 0; }
  .history ul { display: flex; flex-wrap: wrap; gap: .25rem; margin-inline-start: -.625rem; }
  .history button.icon-button { width: 48px; min-height: 48px; }
  .history button[aria-expanded='true'] { border-color: rgb(250 245 235 / .5); }
  .summary { margin-top: .5rem; }
  .hint { margin-top: .125rem; }
  strong { font-weight: 500; }
  strong:is(.succeeded, .running) { color: var(--system); }
  strong.partial { color: var(--partial); }
  strong.failed, [role='alert'] { color: var(--problem); }
  strong.cancelled { color: var(--soft); }
  .libraries { padding: 0 .75rem; margin-inline: -.75rem; border-radius: .625rem; scroll-margin-block: 3.5rem 1.5rem; }
  .libraries li { display: grid; grid-template-columns: minmax(8rem, 1.4fr) 8rem minmax(6rem, 1fr) 9.5rem 7.5rem; align-items: center; gap: 1rem; min-height: 3rem; }
  .libraries li + li { border-top: 1px solid var(--border); }
  .name { overflow-wrap: anywhere; }
  .count { color: var(--muted); font-size: .9375rem; font-variant-numeric: tabular-nums; text-align: end; }
  .count.missing { color: var(--partial); }
  .empty { visibility: hidden; }
  @media (max-width: 64rem) { .overview { grid-template-columns: minmax(0, 1fr); } }
  @media (max-width: 60rem) {
    .libraries li { grid-template-columns: minmax(0, 1fr) auto; gap: .25rem 1rem; padding-block: .75rem; }
    .libraries .level { grid-column: 1 / -1; }
    .libraries .count:nth-of-type(4) { text-align: start; }
  }
</style>
