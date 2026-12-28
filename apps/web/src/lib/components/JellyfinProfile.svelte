<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import Icon from './Icon.svelte';
  import Activity from './Activity.svelte';
  import { newClient } from '../core/client';
  import { collectPages } from '../core/pagination';
  import { MetadataOperation, MetadataCancelled } from '../core/operation.mjs';
  import { changeJellyfinLink } from '../core/jellyfin.mjs';
  import { revokePlayback } from '../core/playback-lifecycle';
  import type { Client, JellyfinSource, JellyfinProfile, JellyfinLink } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import { manage, type Account } from '../core/account';
  let { open, account, onChanged, onClose }: { open: boolean; account?: Account; onChanged: () => void; onClose: () => void } = $props();
  let target = $state('');
  async function assign(profile_id: string) {
    if (!connection || !account || busy || !target || !source) return;
    const member = account.view.users.find(user => user.id === target);
    if (!member || !confirm(`Change the personal Jellyfin profile for ${member.name}?`)) return;
    const op = begin();
    try {
      const view = await op.read(() => manage(connection!, 'profile', { target, value: source, profile_id }));
      op.check();
      account.update(view);
      success = profile_id ? 'Profile assigned.' : 'Profile unlinked.';
    } catch { if (op === operation) error = 'change'; }
    finally { if (op === operation) busy = false; }
  }
  function show(dialog: HTMLDialogElement) {
    dialog.showModal();
    return { destroy: () => dialog.close() };
  }
  const errors = {
    load: 'Could not load your Jellyfin profile settings.',
    conflict: 'The change was not saved. Check the current profile before you try again.',
    change: 'Could not confirm the change. Check the current profile before you try again.'
  };
  let sources = $state<JellyfinSource[]>([]);
  let profiles = $state<JellyfinProfile[]>([]);
  let source = $state('');
  let selected = $state('');
  let link = $state<JellyfinLink | null>(null);
  let known = $state(false);
  let busy = $state(false);
  let error = $state<keyof typeof errors | ''>('');
  let success = $state('');
  let generation = 0;
  let operation: MetadataOperation | undefined;
  let connection: Client | undefined;
  function begin() {
    operation?.cancel();
    connection?.cancel_all();
    const current = ++generation;
    operation = new MetadataOperation(() => generation === current);
    busy = true; error = ''; success = '';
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
    if (!profile && !confirm('Unlink this Jellyfin profile? Playback will be unavailable until you link a profile.')) return;
    revokePlayback();
    const op = begin();
    known = false;
    try {
      const result = await changeJellyfinLink(connection, source, profile, op);
      op.check();
      link = result.link; known = true;
      selected = link?.jellyfin_user_id ?? profiles[0]?.id ?? '';
      if (result.confirmed) success = profile === null ? 'Jellyfin profile unlinked.' : 'Jellyfin profile saved.';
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
  {#if account}<p>Editing {account.view.shared_history ? `${account.view.household} household profile` : 'your personal profile'}.</p>{/if}
  {#if busy}<p role="status" class="busy"><Activity />Checking Jellyfin profile…</p>{/if}
  {#if error}<p role="alert">{errors[error]}</p><button disabled={busy} onclick={() => load()}>Check current profile</button>{/if}
  {#if success}<p role="status">{success}</p>{/if}
  {#if sources.length}
    <label>Jellyfin server<select value={source} disabled={busy} onchange={event => load(event.currentTarget.value)}>{#each sources as entry (entry.id)}<option value={entry.id}>{entry.display_name}</option>{/each}</select></label>
    <p>Current profile: {known ? link ? profiles.find(entry => entry.id === link?.jellyfin_user_id)?.display_name ?? 'Linked profile unavailable' : 'No profile linked' : 'Not confirmed'}</p>
    <label>Profile<select bind:value={selected} disabled={busy || !known || !profiles.length}>{#each profiles as entry (entry.id)}<option value={entry.id}>{entry.display_name}</option>{/each}</select></label>
    {#if known && !profiles.length}<p>No profiles are available to link.</p>{/if}
    <div class="actions">
      <button class="primary" disabled={busy || !known || !profiles.some(entry => entry.id === selected)} onclick={() => change(selected)}>Save Jellyfin profile</button>
      <button disabled={busy || !known || !link} onclick={() => change(null)}>Unlink Jellyfin profile</button>
    </div>
    {#if account?.view.me?.admin}
      <label>Assign a personal profile<select bind:value={target} disabled={busy}>
        <option value="">Choose an account</option>
        {#each account.view.users.filter(user => user.id !== account?.view.me?.id) as user}
          <option value={user.id}>{user.name}</option>
        {/each}
      </select></label>
      <div class="actions">
        <button disabled={busy || !known || !target || !profiles.some(entry => entry.id === selected)} onclick={() => assign(selected)}>Assign selected profile</button>
        <button disabled={busy || !known || !target} onclick={() => assign('')}>Unlink account profile</button>
      </div>
    {/if}
  {:else if !busy && !error}<p>No Jellyfin server is connected.</p>{/if}
</dialog>
{/if}

<style>
  dialog { width: min(30rem, calc(100% - 2rem)); max-height: calc(100dvh - 2rem); padding: clamp(1rem, 4vw, 1.75rem); color: var(--text); background: var(--surface); border-radius: 1rem; border: 1px solid var(--border); }
  dialog::backdrop { background: #000c; }
  header, .actions { display: flex; align-items: center; gap: .75rem; justify-content: space-between; }
  h2 { margin: 0; }
  p { color: var(--muted); font-size: .9375rem; }
  .busy { display: flex; align-items: center; gap: .625rem; }
  label { display: grid; gap: .5rem; margin-top: 1.25rem; }
  select { width: 100%; }
  .actions { margin-top: 1.5rem; flex-wrap: wrap; }
  .actions button { flex: auto; }
</style>
