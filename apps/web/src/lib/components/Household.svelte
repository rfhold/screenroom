<script lang="ts">
  import { onDestroy } from 'svelte';
  import { newClient } from '../core/client';
  import { manage, signIn, type Account } from '../core/account';
  import type { AccountAction, Client, PlaybackDefaults } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import Devices from './Devices.svelte';

  let { account }: { account: Account } = $props();
  const view = $derived(account.view);
  const me = $derived(view.me!);
  const manages = $derived(me.admin || me.manager);
  let busy = $state(false);
  let status = $state('');
  let error = $state('');
  let invite = $state('');
  let current: Client | undefined;
  let disposed = false;
  onDestroy(() => { disposed = true; current?.cancel_all(); });
  async function perform(operation: string, fields: Partial<AccountAction> = {}) {
    if (busy || disposed) return;
    busy = true;
    error = status = '';
    try {
      current = await newClient();
      if (disposed) return;
      if (operation === 'approve') {
        await signIn(current, 'approve', { code: fields.value });
        status = 'Device approved.';
      } else {
        const next = await manage(current, operation, fields);
        if (disposed) return;
        if (operation === 'invite') invite = next.invitation;
        account.update(next);
        status = operation === 'view' ? 'Account refreshed.' : 'Saved.';
      }
    } catch {
      error = operation === 'view' ? 'Could not refresh account.' : 'Change unconfirmed. Refresh the account and check your permissions before trying again.';
    } finally {
      current?.free();
      current = undefined;
      busy = false;
    }
  }
  const field = (form: FormData, key: string) => String(form.get(key) ?? '').trim();
</script>

{#snippet edit(operation: string, label: string, submit: string, value = '', target = '')}
  <form onsubmit={event => {
    event.preventDefault();
    const input = field(new FormData(event.currentTarget), 'value');
    if (operation === 'approve' && !confirm(`Allow the device showing ${input} to sign in as ${me.name}?`)) return;
    void perform(operation, { target, value: input });
    if (operation === 'approve') event.currentTarget.reset();
  }}>
    <label>{label}<input name="value" required maxlength="100" {value} autocomplete="off" /></label>
    <button>{submit}</button>
  </form>
{/snippet}

{#snippet defaults(target: string, label: string, settings: PlaybackDefaults | null)}
  <details>
    <summary>{label}</summary>
    <form onsubmit={event => {
      event.preventDefault();
      const form = new FormData(event.currentTarget);
      void perform('defaults', { target, settings: { audio: field(form, 'audio'), subtitles: field(form, 'subtitles'),
        autoplay: field(form, 'autoplay'), bitrate_kbps: Number(field(form, 'bitrate')) } });
    }}>
      <label>Audio language<input name="audio" maxlength="63" placeholder="Inherit" value={settings?.audio ?? ''} /></label>
      <label>Subtitle language<input name="subtitles" maxlength="63" placeholder="Inherit" value={settings?.subtitles ?? ''} /></label>
      <label>Autoplay<select name="autoplay" value={settings?.autoplay ?? ''}>
        <option value="">Inherit</option><option value="on">On</option><option value="off">Off</option>
      </select></label>
      <label>Maximum bitrate (kbps)<input name="bitrate" type="number" min="0" max="4294967295" placeholder="Inherit" value={settings?.bitrate_kbps || ''} /></label>
      <button>Save {label.toLowerCase()}</button>
    </form>
  </details>
{/snippet}

<section class="plate">
  <h2>{view.household || 'Household'}</h2>
  <fieldset disabled={busy}>
    {#if view.household}
      <p>{me.manager ? 'Household manager' : 'Household member'}{me.admin ? ' · Server administrator' : ''}</p>
      <label class="check"><input type="checkbox" checked={view.shared_history}
        onchange={() => perform('history', { enabled: !view.shared_history })}/>Use household profile and watch history</label>
      {#if manages}{@render edit('rename', 'Household name', 'Rename household', view.household)}{/if}
      {#if !me.admin}
        <button onclick={() => confirm('Leave this household and sign out your other devices?') && perform('move', { target: me.id })}>Leave household</button>
      {/if}
    {:else}
      {@render edit('create', 'Household name', 'Create household')}
    {/if}
    {#if manages}
      <button onclick={() => perform('invite')}>Create invitation</button>
      {#if invite}<p>One-time code, valid for 24 hours: <code>{invite}</code></p><button onclick={() => invite = ''}>Hide code</button>{/if}
    {/if}
    <details>
      <summary>{me.admin ? 'Server accounts' : 'Household members'}</summary>
      {#each (me.admin ? view.users : view.members) as member (member.id)}
        <details>
          <summary>{member.name}{member.id === me.id ? ' (you)' : ''}{member.manager ? ' · Manager' : ''}{member.admin ? ' · Admin' : ''}{!member.enabled ? ' · Disabled' : ''}</summary>
          {#if me.admin}
            {#if member.id !== me.id}{@render edit('name', 'Display name', 'Rename', member.name, member.id)}{/if}
            <form onsubmit={event => {
              event.preventDefault();
              const value = field(new FormData(event.currentTarget), 'household');
              if (value !== member.household_id && confirm(`Change household for ${member.name}? Shared access and other device sessions will reset.`))
                void perform('move', { target: member.id, value });
            }}>
              <label>Household<select name="household" value={member.household_id}>
                <option value="">Unassigned</option>
                {#each view.households as home}<option value={home.id}>{home.display_name}</option>{/each}
              </select></label>
              <button>Change household</button>
            </form>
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
            <button onclick={() => perform('manager', { target: member.id, enabled: !member.manager })}>
              {member.manager ? 'Remove household manager' : 'Make household manager'}</button>
          {/if}
        </details>
      {:else}<p>No members.</p>{/each}
    </details>
    {@render edit('name', 'Your name', 'Save name', me.name, me.id)}
    <button onclick={() => perform('view')}>Refresh account</button>
  </fieldset>
</section>
<section class="plate">
  <h2>Playback defaults</h2>
  <p>This device overrides your profile, then the household. Leave fields blank to inherit. Use language tags such as en or fr-CA, auto, or off for subtitles.</p>
  <fieldset disabled={busy}>
    {@render defaults('device', 'This device', view.device_defaults)}
    {@render defaults('user', 'Your profile', view.user_defaults)}
    {#if manages && view.household}{@render defaults('household', 'Household', view.household_defaults)}{/if}
  </fieldset>
  {#if view.effective}
    <p>In use: {view.effective.audio || 'auto'} audio, {view.effective.subtitles || 'auto'} subtitles, autoplay {view.effective.autoplay || 'on'}, {view.effective.bitrate_kbps ? `${view.effective.bitrate_kbps} kbps` : 'automatic bitrate'}.</p>
  {/if}
</section>
<section class="plate">
  <h2>Device access</h2>
  <p>Only approve a device showing this code that you want to sign in as {me.name}.</p>
  <fieldset disabled={busy}>{@render edit('approve', 'Device code', 'Approve device')}</fieldset>
  <Devices {account} />
</section>
{#if status || error}
  <div class="feedback" role="status">{error || status}<button onclick={() => error = status = ''}>Dismiss</button></div>
{/if}

<style>
  section { padding: 1.25rem; border-radius: 10px; min-width: 0; overflow-wrap: anywhere; }
  fieldset { margin: 0; border: 0; padding: 0; min-width: 0; }
  h2 { font-size: 1.2rem; }
  p { color: var(--soft); }
  form, label { display: grid; gap: .5rem; margin-block: .5rem; }
  button { margin-block: .25rem; }
  .check { display: flex; gap: .75rem; align-items: center; min-height: var(--button-height); }
  details { padding-block: .35rem; border-top: 1px solid var(--border); }
  summary { min-height: var(--button-height); padding: .625rem .25rem; }
  .feedback { position: fixed; bottom: calc(var(--bar) + 1rem); right: 1rem; background: var(--raised); border-radius: 8px; padding: .75rem; max-width: min(24rem, 90vw); z-index: 2; }
  .feedback button { margin-left: .5rem; }
</style>
