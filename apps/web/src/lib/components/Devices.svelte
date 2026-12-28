<script lang="ts">
  import { onDestroy } from 'svelte';
  import { newClient } from '../core/client';
  import { connect, type Account } from '../core/account';
  import type { Client, DeviceInfo, DeviceView, DeviceAction } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import Waiting from './Waiting.svelte';
  import Sheet from './Sheet.svelte';
  import Icon from './Icon.svelte';

  let { account, itemId, title }: { account: Account; itemId?: string; title?: string } = $props();
  let stop = $state<DeviceInfo>();
  let notice: ReturnType<typeof setTimeout>;
  let sending = $state(false);
  let open = $state(false);
  let view = $state<DeviceView>();
  let busy = $state(false);
  let error = $state('');
  let status = $state('');
  let current: Client | undefined;
  let version = 0;
  let interval: ReturnType<typeof setInterval>;
  const visible = $derived(view?.devices.filter(device => !itemId ||
    device.can_control && device.id !== account.view.device_id) ?? []);
  const label = (device: DeviceInfo) => `${device.name} · ${device.id.slice(0, 6)}`;
  const progress = (device: DeviceInfo) => `${Math.floor(device.position_ms / 60000)}:${String(Math.floor(device.position_ms / 1000) % 60).padStart(2, '0')}`;
  function cancel() {
    version++;
    clearInterval(interval);
    current?.cancel_all();
    current = undefined;
    busy = sending = false;
  }
  onDestroy(() => { cancel(); clearTimeout(notice); });
  function toggle(next: boolean) {
    cancel();
    open = next;
    stop = undefined;
    error = '';
    if (!open) { view = undefined; return; }
    status = '';
    void request();
    interval = setInterval(() => { if (!stop && !error && !document.hidden) void request(); }, 10000);
  }
  async function request(operation = 'list', device?: DeviceInfo, fields: Partial<DeviceAction> = {}) {
    if (busy) {
      if (!device || sending) return;
      current?.cancel_all();
      current = undefined;
    }
    const id = ++version;
    busy = true;
    sending = !!device || !!error;
    error = '';
    if (device) status = '';
    let api: Client | undefined;
    try {
      api = await newClient();
      if (id !== version) return;
      current = api;
      if (device) {
        await connect(api, operation, { target: device.id, session_id: device.session_id, ...fields });
        if (id !== version) return;
        status = ['share', 'allow', 'revoke'].includes(operation) ? 'Device updated.' : `Command sent to ${label(device)}.`;
        clearTimeout(notice);
        notice = setTimeout(() => status = '', 3500);
        stop = undefined;
        if (itemId) { toggle(false); return; }
      }
      const result = await connect(api, 'list');
      if (id === version) view = result;
    } catch {
      if (id === version) error = device && !status ? 'Change unconfirmed. Refresh devices before trying again.' : 'Could not refresh devices.';
    } finally {
      api?.free();
      if (id === version) { busy = sending = false; current = undefined; }
    }
  }
</script>

<button class:manage={!itemId} aria-haspopup="dialog" onclick={() => toggle(true)}>
  <Icon name="devices"/>{itemId ? 'Play on…' : 'Devices and activity'}<Icon name={itemId ? 'down' : 'right'} size={16}/>
</button>
{#if open}
  <Sheet title={itemId ? `Play “${title}” on…` : 'Devices and activity'} close={() => toggle(false)} busy={sending}>
    {#if status}<p role="status">{status}</p>{/if}
    {#if error && !stop}<p role="alert">{error}</p>{/if}
    {#if !view && busy}<Waiting shape="rows" label="Loading devices…" />{/if}
    {#if view && !visible.length}<p>No {itemId ? 'other available' : 'online'} devices.</p>{/if}
    {#each visible as device (device.id)}
      {@const here = device.id === account.view.device_id}
      {#if itemId}
        <button class="choice" disabled={sending || !!error} onclick={() => request('play', device, { item_id: itemId })}>
          <Icon name="shows"/><span>{label(device)}<small>{device.user_name} · {device.title || device.state}</small></span>
        </button>
      {:else}
      <fieldset disabled={sending || !!error}>
        <legend>{label(device)} · {device.user_name}{here ? ' (this device)' : ''}</legend>
        <p>{device.state}{device.title ? ` · ${device.title} · ${progress(device)}` : ''}</p>
          {#if device.user_id === account.view.me?.id}
            {#if account.view.household}
              <label><input type="checkbox" checked={device.shared}
                onchange={event => {
                  event.currentTarget.checked = device.shared;
                  void request('share', device, { state: device.shared ? 'off' : 'on' });
                }}/>Shared household device</label>
              <label><input type="checkbox" checked={device.shared || device.allow_control} disabled={device.shared}
                onchange={event => {
                  event.currentTarget.checked = device.allow_control;
                  void request('allow', device, { state: device.allow_control ? 'off' : 'on' });
                }}/>{device.shared ? 'Household control is on while shared' : 'Allow household control when personal'}</label>
            {/if}
            {#if !here}<button onclick={() => confirm(`Sign out ${label(device)}?`) && request('revoke', device)}>Sign out device</button>{/if}
          {/if}
          {#if !here && device.session_id}
            {#if device.can_control}
              <button onclick={() => request(device.state === 'paused' ? 'resume' : 'pause', device)}>{device.state === 'paused' ? 'Resume' : 'Pause'}</button>
              {#if device.duration_ms}
                <label>Seek<input type="range" min="0" max={device.duration_ms} value={device.position_ms} step="1000"
                  onchange={event => request('seek', device, { position_ms: event.currentTarget.valueAsNumber })}/></label>
              {/if}
            {/if}
            {#if device.can_stop}
              <button aria-haspopup="dialog" onclick={() => stop = device}>Stop playback…</button>
            {/if}
          {/if}
      </fieldset>
      {/if}
    {/each}
    <button disabled={busy} onclick={() => request()}><Icon name="refresh"/>Refresh devices</button>
    {#if !itemId && view}
      <h3>Recent playback</h3>
      {#each view.history as entry}
        <p><strong>{entry.title}</strong> · {progress(entry)}<br/>{entry.user_name} · {entry.name} · {new Date(entry.updated).toLocaleString()}</p>
      {:else}<p>No recent playback.</p>{/each}
    {/if}
  </Sheet>
  {#if stop}
    {@const selected = stop}
    <Sheet title={`Stop playback on ${label(selected)}?`} close={() => stop = undefined} busy={sending}>
      <form onsubmit={event => {
        event.preventDefault();
        void request('stop', selected, { message: String(new FormData(event.currentTarget).get('message')) });
      }}>
        <label>Stop message (optional)<input name="message" maxlength="300" /></label>
        <button disabled={busy || !!error}>Stop playback</button>
      </form>
      {#if error}<p role="alert">{error}</p>{/if}
    </Sheet>
  {/if}
{:else if status}
  <p role="status" class="toast">{status}</p>
{/if}

<style>
  .manage, .choice { width: 100%; text-align: left; justify-content: start; }
  .choice span { display: grid; gap: .2rem; }
  small { color: var(--muted); }
  .toast { position: fixed; bottom: calc(var(--bar) + 1rem); right: 1rem; max-width: 90vw; background: var(--raised); padding: 1rem; border-radius: .75rem; z-index: 3; }
  fieldset { margin: 1rem 0; padding: .75rem; border: 1px solid var(--border); min-width: 0; border-radius: 8px; }
  label { display: flex; flex-wrap: wrap; align-items: center; min-height: var(--button-height); gap: .5rem; }
  input:not([type=checkbox]) { width: 100%; }
  p { color: var(--soft); overflow-wrap: anywhere; }
  .manage, .choice, fieldset button { margin-block: .25rem; }
</style>
