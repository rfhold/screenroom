<script lang="ts">
  import { onDestroy } from 'svelte';
  import { newClient } from '../core/client';
  import { connect, type Account } from '../core/account';
  import type { Client, DeviceInfo, DeviceView, DeviceAction } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import Waiting from './Waiting.svelte';

  let { account, itemId }: { account: Account; itemId?: string } = $props();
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
  const progress = (device: DeviceInfo) => `${Math.floor(device.position_ms / 60000)}:${String(Math.floor(device.position_ms / 1000) % 60).padStart(2, '0')}`;
  function cancel() {
    version++;
    clearInterval(interval);
    current?.cancel_all();
    busy = false;
  }
  onDestroy(cancel);
  function toggle() {
    cancel();
    if (!open) { view = undefined; return; }
    void request();
    interval = setInterval(() => { if (!error && !document.hidden) void request(); }, 10000);
  }
  async function request(operation = 'list', device?: DeviceInfo, fields: Partial<DeviceAction> = {}) {
    if (busy) return;
    const id = ++version;
    busy = true;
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
        status = ['share', 'allow', 'revoke'].includes(operation) ? 'Device updated.' : `Command sent to ${device.name}.`;
      }
      const result = await connect(api, 'list');
      if (id === version) view = result;
    } catch {
      if (id === version) error = device && !status ? 'Change unconfirmed. Refresh devices before trying again.' : 'Could not refresh devices.';
    } finally {
      api?.free();
      if (id === version) { busy = false; current = undefined; }
    }
  }
</script>

<details ontoggle={event => { open = event.currentTarget.open; toggle(); }}>
  <summary>{itemId ? 'Play on…' : 'Devices and activity'}</summary>
  {#if open}
    <button disabled={busy} onclick={() => request()}>Refresh devices</button>
    {#if status}<p role="status">{status}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if !view && busy}<Waiting shape="rows" label="Loading devices…" />{/if}
    {#if view && !visible.length}<p>No {itemId ? 'other available' : 'online'} devices.</p>{/if}
    {#each visible as device (device.id)}
      {@const here = device.id === account.view.device_id}
      <fieldset disabled={busy || !!error}>
        <legend>{device.name} · {device.user_name}{here ? ' (this device)' : ''}</legend>
        <p>{device.state}{device.title ? ` · ${device.title} · ${progress(device)}` : ''}</p>
        {#if itemId}
          <button onclick={() => request('play', device, { item_id: itemId })}>Play on {device.name}</button>
        {:else}
          {#if device.user_id === account.view.me?.id}
            {#if account.view.household}
              <label><input type="checkbox" checked={device.shared}
                onchange={() => request('share', device, { state: device.shared ? 'off' : 'on' })}/>Shared household device</label>
              <label><input type="checkbox" checked={device.allow_control}
                onchange={() => request('allow', device, { state: device.allow_control ? 'off' : 'on' })}/>Allow household control when personal</label>
            {/if}
            {#if !here}<button onclick={() => confirm(`Sign out ${device.name}?`) && request('revoke', device)}>Sign out device</button>{/if}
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
              <form onsubmit={event => {
                event.preventDefault();
                void request('stop', device, { message: String(new FormData(event.currentTarget).get('message')) });
              }}>
                <label>Stop message<input name="message" maxlength="300" /></label><button>Stop playback</button>
              </form>
            {/if}
          {/if}
        {/if}
      </fieldset>
    {/each}
    {#if !itemId && view}
      <h3>Recent playback</h3>
      {#each view.history as entry}
        <p><strong>{entry.title}</strong> · {progress(entry)}<br/>{entry.user_name} · {entry.name} · {new Date(entry.updated).toLocaleString()}</p>
      {:else}<p>No recent playback.</p>{/each}
    {/if}
  {/if}
</details>

<style>
  summary { padding: .6rem .25rem; min-height: var(--button-height); }
  details { min-width: 0; max-width: 100%; }
  fieldset { margin: 1rem 0; padding: .75rem; border: 1px solid var(--border); min-width: 0; border-radius: 8px; }
  label { display: flex; flex-wrap: wrap; align-items: center; min-height: var(--button-height); gap: .5rem; }
  input:not([type=checkbox]) { width: 100%; }
  p { color: var(--soft); overflow-wrap: anywhere; }
  button { margin-block: .5rem; }
</style>
