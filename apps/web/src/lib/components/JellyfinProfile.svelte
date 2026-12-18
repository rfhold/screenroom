<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import Icon from './Icon.svelte';
  import { newClient } from '../core/client';
  import { collectPages } from '../core/pagination';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { changeJellyfinLink } from '../core/jellyfin.mjs';
  import { revokePlayback } from '../core/playback-lifecycle';
  import type { Client, JellyfinSource, JellyfinProfile, JellyfinLink } from '../../../../../target/client-core/wasm/screenroom_client_core';
  let { open, onChanged, maintenance, onClose }: { open: boolean; onChanged: () => void; maintenance: boolean; onClose: () => void } = $props();
  function show(dialog: HTMLDialogElement) {
    dialog.showModal();
    return { destroy: () => dialog.close() };
  }
  const errors = {
    load: ['Could not load your Jellyfin profile settings.', 'Unable to read Jellyfin profile settings. Retry to read the server state.'],
    conflict: ['Screenroom could not confirm the change. Check the current profile below before you try again.', 'The requested change was not confirmed. Current server state is shown; choose a profile before trying again.'],
    change: ['Screenroom could not confirm the change. Check the current profile without repeating the change.', 'Profile change could not be confirmed. Retry reads server state only; the change will not be repeated.'],
  };
  let sources = $state<JellyfinSource[]>([]);
  let profiles = $state<JellyfinProfile[]>([]);
  let source = $state('');
  let selected = $state('');
  let link = $state<JellyfinLink | null>(null);
  let known = $state(false);
  let busy = $state(false);
  let error = $state<keyof typeof errors | ''>('');
  let success = $state<{ unlinked: boolean; ambiguous: boolean }>();
  let generation = 0;
  let operation: MetadataOperation | undefined;
  let connection: Client | undefined;
  function begin() {
    operation?.cancel();
    connection?.cancel_all();
    const current = ++generation;
    operation = new MetadataOperation(() => generation === current);
    busy = true; error = ''; success = undefined;
    return operation;
  }
  async function load(target = source) {
    const op = begin();
    known = false; profiles = [];
    try {
      const c = connection ??= await op.read(() => newClient(3000));
      c.invalidate_reads();
      sources = await collectPages(async page => {
        const response = await c.list_jellyfin_sources(page);
        return { entries: response.sources, next_page_token: response.next_page_token };
      }, undefined, entry => entry.id, op);
      source = sources.some(entry => entry.id === target) ? target : sources[0]?.id ?? '';
      if (source) {
        const id = source;
        profiles = await collectPages(async page => {
          const response = await c.list_jellyfin_profiles(id, page);
          return { entries: response.profiles, next_page_token: response.next_page_token };
        }, undefined, entry => entry.id, op);
        link = await op.read(() => c.get_jellyfin_link(id));
        selected = link?.jellyfin_user_id ?? profiles[0]?.id ?? '';
        known = true;
      }
    } catch (cause) {
      if (!(cause instanceof MetadataCancelled) && op === operation) {
        connection?.cancel_all();
        error = 'load';
      }
    } finally { if (op === operation) busy = false; }
  }
  async function change(profile: string | null) {
    if (!connection || !known || busy) return;
    revokePlayback();
    const op = begin();
    known = false;
    try {
      const result = await changeJellyfinLink(connection, source, profile, op);
      op.check();
      link = result.link; known = true;
      selected = link?.jellyfin_user_id ?? profiles[0]?.id ?? '';
      if (result.confirmed) success = { unlinked: profile === null, ambiguous: result.ambiguous };
      else error = 'conflict';
    } catch (cause) {
      if (!(cause instanceof MetadataCancelled) && op === operation) {
        connection?.cancel_all();
        error = 'change';
      }
    } finally {
      if (op === operation) {
        busy = false;
        onChanged();
      }
    }
  }
  $effect(() => {
    if (open) untrack(() => { if (!busy) void load(); });
  });
  onDestroy(() => { generation++; operation?.cancel(); connection?.cancel_all(); });
</script>

{#if open}
<dialog use:show aria-labelledby="jellyfin-profile-title" aria-busy={busy} oncancel={event => { event.preventDefault(); onClose(); }}>
  <header>
    <h2 id="jellyfin-profile-title">Jellyfin profile</h2>
    <button class="icon-button" aria-label="Close profile" onclick={onClose}><Icon name="close" /></button>
  </header>
  <p>Choose whose watch history and playback settings to use. This does not sign you in.</p>
  {#if busy}<p role="status">{maintenance ? 'Loading Jellyfin profile settings…' : 'Checking Jellyfin profile…'}</p>{/if}
  {#if error}<p role="alert">{errors[error][maintenance ? 1 : 0]}</p><button disabled={busy} onclick={() => load()}>{maintenance ? 'Retry Jellyfin settings' : 'Check current profile'}</button>{/if}
  {#if success}
    <p role="status">{maintenance ? (success.ambiguous ? 'Server state checked: profile change is saved.' : 'Profile change saved on the server.') : (success.unlinked ? 'Jellyfin profile unlinked.' : 'Jellyfin profile saved.')}</p>
  {/if}
  {#if sources.length}
    <label>{maintenance ? 'Jellyfin source' : 'Jellyfin library source'}<select value={source} disabled={busy} onchange={event => load(event.currentTarget.value)}>{#each sources as entry (entry.id)}<option value={entry.id}>{entry.display_name}</option>{/each}</select></label>
    <p>Current profile: {known ? link ? profiles.find(entry => entry.id === link?.jellyfin_user_id)?.display_name ?? (maintenance ? 'Linked profile unavailable in choices' : 'Linked profile unavailable') : (maintenance ? 'Not linked' : 'No profile linked') : 'Not confirmed'}</p>
    <label>Profile<select bind:value={selected} disabled={busy || !known || !profiles.length}>{#each profiles as entry (entry.id)}<option value={entry.id}>{entry.display_name}</option>{/each}</select></label>
    {#if known && !profiles.length}<p>{maintenance ? 'No enabled profiles are available.' : 'No profiles are available to link.'}</p>{/if}
    <div class="actions">
      <button class="primary" disabled={busy || !known || !profiles.some(entry => entry.id === selected)} onclick={() => change(selected)}>Save Jellyfin profile</button>
      <button disabled={busy || !known || !link} onclick={() => change(null)}>Unlink Jellyfin profile</button>
    </div>
  {:else if !busy && !error}<p>No Jellyfin sources are available.</p>{/if}
</dialog>
{/if}

<style>
  dialog { width: min(30rem, calc(100% - 2rem)); max-height: calc(100dvh - 2rem); padding: clamp(1rem, 4vw, 1.75rem); color: var(--text); background: var(--surface); border-radius: 1.25rem; border: 1px solid var(--border); }
  dialog::backdrop { background: #050609bf; }
  header, .actions { display: flex; align-items: center; gap: .75rem; justify-content: space-between; }
  h2 { margin: 0; }
  p { color: var(--muted); font-size: .9375rem; }
  label { display: grid; gap: .5rem; margin-top: 1.25rem; }
  select { width: 100%; }
  .actions { margin-top: 1.5rem; flex-wrap: wrap; }
  .actions button { flex: auto; }
</style>
