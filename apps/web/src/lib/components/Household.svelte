<script lang="ts">
  import { onDestroy } from 'svelte';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { newClient } from '../core/client';
  import { manage, signIn, type Account } from '../core/account';
  import type { AccountAction, Client, PlaybackDefaults } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import Devices from './Devices.svelte';
  import Sheet from './Sheet.svelte';
  import Icon from './Icon.svelte';
  import { clearPair, deviceCode, pendingPair } from '../core/pairing';

  let { account }: { account: Account } = $props();
  const view = $derived(account.view);
  const me = $derived(view.me!);
  const manages = $derived(me.admin || me.manager);
  let busy = $state(false);
  let status = $state('');
  let error = $state('');
  let invite = $state('');
  let members = $state(false);
  let edit = $state<{ operation: string; label: string; target: string; value: string }>();
  let defaults = $state<{ target: string; label: string; settings: PlaybackDefaults | null }>();
  let timer: ReturnType<typeof setTimeout>;
  const reviewing = $derived(!!$pendingPair || edit?.operation === 'approve');
  function close() {
    edit = defaults = undefined;
    error = invite = '';
    clearPair();
  }
  let current: Client | undefined;
  let disposed = false;
  onDestroy(() => { disposed = true; current?.cancel_all(); clearTimeout(timer); clearPair(); });
  async function perform(operation: string, fields: Partial<AccountAction> = {}) {
    if (busy || disposed) return;
    busy = true;
    error = status = '';
    try {
      current = await newClient();
      if (disposed) return;
      if (operation === 'approve') {
        await signIn(current, 'approve', { code: fields.value });
        if (disposed) return;
        close();
        status = 'Device approved. Return to Screenroom on that device.';
      } else {
        const next = await manage(current, operation, fields);
        if (disposed) return;
        close();
        if (operation === 'invite') invite = next.invitation;
        account.update(next);
        status = operation === 'view' ? 'Account refreshed.' : 'Saved.';
      }
      clearTimeout(timer);
      timer = setTimeout(() => status = '', 3500);
    } catch {
      error = operation === 'approve' ? 'Approval unconfirmed. Check the code and connection, or request a new code.'
        : operation === 'view' ? 'Could not refresh account.' : 'Change unconfirmed. Refresh the account and check your permissions before trying again.';
    } finally {
      current?.free();
      current = undefined;
      busy = false;
    }
  }
  const field = (form: FormData, key: string) => String(form.get(key) ?? '').trim();
</script>

{#snippet action(operation: string, label: string, value = '', target = '')}
  <button aria-haspopup="dialog" onclick={() => { error = ''; edit = { operation, label, target, value }; }}>
    <Icon name={operation === 'approve' ? 'pair' : 'edit'} />{label}
  </button>
{/snippet}

{#snippet playback(target: string, label: string, settings: PlaybackDefaults | null)}
  <button aria-haspopup="dialog" onclick={() => { error = ''; defaults = { target, label, settings }; }}>
    {label}<Icon name="right" size={18}/>
  </button>
{/snippet}

<section class="plate profile">
  <Icon name="profile" size={36} />
  <div><h2>{me.name || 'Profile'}</h2><span>{view.shared_history ? 'Household watch history and playback' : 'Personal watch history and playback'}</span></div>
  <fieldset disabled={busy}>
    {@render action('name', 'Edit your name', me.name, me.id)}
    {#if me.admin}
      <button data-entry aria-haspopup="dialog" onclick={() => goto(page.url.href, { shallow: true, state: { profile: true } })}>Jellyfin profile</button>
    {/if}
    <button class="icon-button" aria-label="Refresh account" title="Refresh account" onclick={() => perform('view')}><Icon name="refresh" /></button>
    <button onclick={() => confirm('Sign out of this browser?') && account.logout()}><Icon name="logout" />Sign out</button>
  </fieldset>
</section>
<section class="plate">
  <h2><Icon name="devices" />Devices</h2>
  <p>Sign in another screen or control playback.</p>
  <fieldset disabled={busy}>{@render action('approve', 'Enter a device code')}</fieldset>
  <Devices {account} />
</section>
<section class="plate">
  <h2><Icon name="filter" />Playback defaults</h2>
  {#if view.effective}
    <p>In use: {view.effective.audio || 'auto'} audio, {view.effective.subtitles || 'auto'} subtitles, autoplay {view.effective.autoplay || 'on'}, {view.effective.bitrate_kbps ? `${view.effective.bitrate_kbps} kbps` : 'automatic bitrate'}.</p>
  {/if}
  <fieldset disabled={busy}>
    {@render playback('device', 'This device', view.device_defaults)}
    {@render playback('user', 'Your profile', view.user_defaults)}
    {#if manages && view.household}{@render playback('household', 'Household', view.household_defaults)}{/if}
  </fieldset>
</section>
<section class="plate">
  <h2><Icon name="home" />{view.household || 'Household'}</h2>
  <fieldset disabled={busy}>
    {#if view.household}
      <p>{me.manager ? 'Household manager' : 'Household member'}{me.admin ? ' · Server administrator' : ''}</p>
      <label class="check"><input type="checkbox" checked={view.shared_history}
        onchange={event => {
          event.currentTarget.checked = view.shared_history;
          void perform('history', { enabled: !view.shared_history });
        }}/>Use household profile and watch history</label>
      {#if manages}{@render action('rename', 'Rename household', view.household)}{/if}
      {#if !me.admin}
        <button onclick={() => confirm('Leave this household and sign out your other devices?') && perform('move', { target: me.id })}>Leave household</button>
      {/if}
    {:else}
      {@render action('create', 'Create household')}
    {/if}
    {#if manages}
      <button onclick={() => perform('invite')}>Create invitation</button>
    {/if}
    <button aria-haspopup="dialog" onclick={() => { members = true; error = ''; }}><Icon name="profile" />{me.admin ? 'Server accounts' : 'Household members'}</button>
  </fieldset>
</section>

{#snippet feedback()}
  {#if status}<p class="feedback" role="status"><Icon name="check"/>{status}</p>{/if}
  {#if error}<p role="alert">{error} <button onclick={() => error = ''}>Dismiss</button></p>{/if}
{/snippet}

{#if members}
  <Sheet title={me.admin ? 'Server accounts' : 'Household members'} close={() => { members = false; error = ''; }} {busy}>
    <fieldset disabled={busy}>
      {#each (me.admin ? view.users : view.members) as member (member.id)}
        <details>
          <summary>{member.name}{member.id === me.id ? ' (you)' : ''}{member.manager ? ' · Manager' : ''}{member.admin ? ' · Admin' : ''}{!member.enabled ? ' · Disabled' : ''}</summary>
          {#if me.admin}
            {#if member.id !== me.id}{@render action('name', 'Rename', member.name, member.id)}{/if}
            {@render action('move', 'Change household', member.household_id, member.id)}
            <button onclick={() => confirm(`Change administrator rights for ${member.name}?`) && perform('admin', { target: member.id, enabled: !member.admin })}>
              {member.admin ? 'Remove server admin' : 'Make server admin'}</button>
            {#if me.id !== member.id}
              <button onclick={() => confirm(`Change account access for ${member.name}?`) && perform('enabled', { target: member.id, enabled: !member.enabled })}>
                {member.enabled ? 'Disable account' : 'Enable account'}</button>
            {/if}
          {:else if me.manager && member.id !== me.id && !member.manager && !member.admin}
            <button onclick={() => confirm(`Remove ${member.name} from this household?`) && perform('move', { target: member.id })}>Remove member</button>
          {/if}
          {#if member.household_id && (me.admin || me.manager && !member.admin)}
            <button onclick={() => confirm(`Change household manager rights for ${member.name}?`) && perform('manager', { target: member.id, enabled: !member.manager })}>
              {member.manager ? 'Remove household manager' : 'Make household manager'}</button>
          {/if}
        </details>
      {:else}<p>No members.</p>{/each}
    </fieldset>
    {#if !edit}{@render feedback()}{/if}
  </Sheet>
{/if}
{#if reviewing || edit}
  {@const operation = reviewing ? 'approve' : edit!.operation}
  {@const target = edit?.target ?? ''}
  {@const member = view.users.find(user => user.id === target)}
  <Sheet title={reviewing ? 'Approve device' : edit!.label} {close} {busy}>
    <form onsubmit={event => {
      event.preventDefault();
      let value = field(new FormData(event.currentTarget), 'value');
      if (reviewing) {
        value = deviceCode(value);
        if (!value) { error = 'Enter the eight characters shown on your device.'; return; }
        if (!confirm(`Allow the device showing ${value} to sign in as ${me.name}?`)) return;
        if ($pendingPair && Date.now() >= $pendingPair.expires) { close(); return; }
      }
      if (operation === 'move' && (!member || value === member.household_id ||
        !confirm(`Change household for ${member.name}? Shared access and other device sessions will reset.`))) return;
      void perform(operation, { target, value });
    }}>
      {#if reviewing}
        <p>Only continue if the device you want to sign in as <strong>{me.name}</strong> shows this code.</p>
        <label>Device code<input name="value" required autocapitalize="characters" placeholder="XXXX-XXXX"
          value={$pendingPair?.code ?? ''} autocomplete="off" /></label>
      {:else if operation === 'move'}
        <label>Household for {member?.name}<select name="value" value={edit?.value}>
          <option value="">Unassigned</option>
          {#each view.households as home}<option value={home.id}>{home.display_name}</option>{/each}
        </select></label>
      {:else}
        <label>{operation === 'name' ? 'Display name' : 'Household name'}<input name="value" required maxlength="100" value={edit?.value} autocomplete="off" /></label>
      {/if}
      <button disabled={busy}>{reviewing ? 'Approve device' : 'Save'}</button>
    </form>
    {#if error}<p role="alert">{error}</p>{/if}
  </Sheet>
{:else if defaults}
  {@const settings = defaults.settings}
  {@const target = defaults.target}
  <Sheet title={`Playback · ${defaults.label}`} {close} {busy}>
    <form onsubmit={event => {
      event.preventDefault();
      const form = new FormData(event.currentTarget);
      void perform('defaults', { target, settings: { audio: field(form, 'audio'), subtitles: field(form, 'subtitles'),
        autoplay: field(form, 'autoplay'), bitrate_kbps: Number(field(form, 'bitrate')) } });
    }}>
      <p>Device settings override your profile, then the household. Leave fields blank to inherit. Use language tags like en or fr-CA, or auto or off for subtitles.</p>
      <label>Audio language<input name="audio" maxlength="63" placeholder="Inherit" value={settings?.audio ?? ''} /></label>
      <label>Subtitle language<input name="subtitles" maxlength="63" placeholder="Inherit" value={settings?.subtitles ?? ''} /></label>
      <label>Autoplay<select name="autoplay" value={settings?.autoplay ?? ''}>
        <option value="">Inherit</option><option value="on">On</option><option value="off">Off</option>
      </select></label>
      <label>Maximum bitrate (kbps)<input name="bitrate" type="number" min="0" max="4294967295" placeholder="Inherit" value={settings?.bitrate_kbps || ''} /></label>
      <button disabled={busy}>Save</button>
    </form>
    {#if error}<p role="alert">{error}</p>{/if}
  </Sheet>
{:else if invite}
  <Sheet title="One-time invitation" {close}>
    <p>Valid for 24 hours.</p><code>{invite}</code>
    <button onclick={close}>Hide code</button>
  </Sheet>
{:else if !members}
  {@render feedback()}
{/if}

<style>
  section { padding: 1.25rem; border-radius: 10px; min-width: 0; overflow-wrap: anywhere; }
  .profile { grid-column: 1 / -1; }
  .profile, .profile fieldset { display: flex; align-items: center; flex-wrap: wrap; gap: .75rem; }
  .profile button { width: auto; margin: 0; }
  .profile div { flex: 1; min-width: min(10rem, 100%); color: var(--muted); }
  .profile h2 { margin: 0 0 .25rem; color: var(--text); }
  fieldset { margin: 0; border: 0; padding: 0; min-width: 0; }
  h2 { display: flex; align-items: center; gap: .75rem; font-size: 1.2rem; }
  p { color: var(--soft); }
  button { margin-block: .25rem; width: 100%; justify-content: start; }
  form button { justify-content: center; }
  .check { display: flex; gap: .75rem; align-items: center; min-height: var(--button-height); }
  details { padding-block: .35rem; border-top: 1px solid var(--border); }
  summary { min-height: var(--button-height); padding: .625rem .25rem; }
  .feedback { display: flex; align-items: center; gap: .5rem; background: var(--raised); border-radius: 8px; padding: .75rem; }
  :global(.settings) > :is(.feedback, [role="alert"]) { position: fixed; bottom: calc(var(--bar) + 1rem); right: 1rem; max-width: min(24rem, 90vw); z-index: 2; background: var(--raised); padding: .75rem; }
</style>
