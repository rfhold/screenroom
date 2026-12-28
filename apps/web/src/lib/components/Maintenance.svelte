<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { focusControl } from '../core/remote';
  import type { OperatorClient } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import { newOperatorClient } from '../core/operator';
  import { OwnedReads } from '../core/owned-reads';
  import { operatorError } from '../core/operator-state';
  import { getSync, listSyncLog, runSync, type OperatorSync } from '../core/sync';
  import { clock, pollDelay } from '../core/sync-view';
  import AddServer from './AddServer.svelte';
  import DotIcon from './DotIcon.svelte';
  import SyncJob from './SyncJob.svelte';
  import Waiting from './Waiting.svelte';
  let client: OperatorClient | undefined;
  let reads: OwnedReads | undefined;
  let sync = $state.raw<OperatorSync | null>(null);
  let error = $state('');
  let added = $state(false);
  let starting = $state<Record<string, boolean>>({});
  let startErrors = $state<Record<string, string>>({});
  let timer: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;
  const request = <T,>(work: (client: OperatorClient) => Promise<T>) =>
    client && reads ? reads.read(() => work(client!)) : Promise.reject({ code: 'unavailable' });
  async function poll() {
    clearTimeout(timer);
    const current = ++generation;
    try {
      const next = await request(getSync);
      if (current !== generation) return;
      sync = next; error = '';
    } catch (cause) {
      if (current !== generation) return;
      error = operatorError(cause);
    }
    if (!document.hidden) timer = setTimeout(poll, pollDelay(sync));
  }
  async function pollAndFocus() {
    await poll();
    await tick();
    const entry = document.querySelector<HTMLElement>('main [data-entry]');
    if (entry && (!document.activeElement || document.activeElement === document.body)) focusControl(entry);
  }
  function saved() { added = true; void pollAndFocus(); }
  function pause() { clearTimeout(timer); generation++; }
  async function start(source: string) {
    if (starting[source]) return;
    pause();
    starting[source] = true; startErrors[source] = '';
    try {
      const { run } = await request(client => runSync(client, source));
      if (sync) sync = { ...sync, jobs: sync.jobs.map(job => job.source_id === source ? { ...job, state: 'running', current: run } : job) };
    } catch (cause) { startErrors[source] = operatorError(cause); }
    finally { starting[source] = false; }
    if (reads) void poll();
  }
  onMount(() => {
    let disposed = false;
    void newOperatorClient().then(api => {
      if (disposed) { api.free(); return; }
      client = api; reads = new OwnedReads(api);
      void poll();
    }).catch(() => { error = 'Library management is unavailable on this connection.'; });
    return () => { disposed = true; pause(); reads?.dispose(); client = undefined; reads = undefined; };
  });
</script>

<svelte:document onvisibilitychange={() => { if (document.hidden) pause(); else if (client) void poll(); }} />
<div class="content">
  <div class="heading"><h1>Libraries</h1><a class="button" href="/libraries">Browse libraries</a>{#if sync ? sync.jobs.length : error}<AddServer first={false} onSaved={saved} />{/if}</div>
  {#if added}<p role="status" class="stale">Server added. Its first sync starts by itself.</p>{/if}
  {#if sync}
    {#if error}<p role="status" class="stale">Could not refresh. Showing the state at {clock(sync.as_of)}.</p>{/if}
    {#each sync.jobs as job (job.source_id)}
      <SyncJob {job} now={sync.as_of} starting={!!starting[job.source_id]} error={startErrors[job.source_id] ?? ''}
        start={() => start(job.source_id)} readLog={(run, after) => request(client => listSyncLog(client, job.source_id, run, after))} />
    {:else}
      <div class="empty"><DotIcon name="libraries" /><h2>No servers connected</h2><p>Add your Jellyfin server. Syncing then runs in the background.</p><AddServer first onSaved={saved} /></div>
    {/each}
  {:else if error}<div class="empty"><DotIcon name="warning" tone="#ff7a69" /><p role="alert">{error}</p><button class="primary" data-entry onclick={() => { error = ''; void pollAndFocus(); }}>Try again</button></div>
  {:else}<Waiting shape="rows" label="Loading sync status" />{/if}
</div>

<style>
  .content { display: grid; gap: 1rem; max-width: 84rem; margin-inline: auto; }
  .heading { display: flex; flex-wrap: wrap; align-items: start; justify-content: space-between; gap: .75rem; min-height: 44px; }
  h1 { line-height: 44px; }
  .heading > :global(.add) { flex: 1; }
  .empty { display: grid; justify-items: center; text-align: center; gap: .5rem; margin-top: 8vh; }
  .empty :is(h2, p) { margin: 0; }
  .empty > :global(.add) { width: 100%; margin-top: .75rem; }
  p { color: var(--muted); }
  .stale { margin: 0; }
</style>
