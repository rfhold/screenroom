<script lang="ts">
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { onMount } from 'svelte';
  import { client } from '../core/client';
  import { defaultTypes, loadTypes, saveTypes } from '../core/search';
  import { MetadataOperation } from '../core/operation.mjs';
  import Icon from './Icon.svelte';
  import Waiting from './Waiting.svelte';
  import Household from './Household.svelte';
  import type { Account } from '../core/account';
  let { account }: { account: Account } = $props();

  const labels = { Movie: 'Movies', Series: 'Shows', Episode: 'Episodes' };
  const kinds = Object.keys(labels) as (keyof typeof labels)[];
  let selected = $state(defaultTypes());
  let available = $state<typeof kinds>([]);
  let error = $state('');
  let busy = $state(false);
  let saved = $state(false);
  let operation: MetadataOperation;
  async function read() {
    operation?.cancel();
    const op = operation = new MetadataOperation();
    busy = true;
    error = '';
    try {
      const api = await op.read(client);
      const [types, capabilities] = await op.read(() => Promise.all([
        loadTypes(op), api.get_search_capabilities()
      ]));
      available = kinds.filter(kind => capabilities.types.some(type => type.toLowerCase() === kind.toLowerCase()));
      selected = types;
      if (available.length && !available.some(kind => selected[kind])) selected[available[0]] = true;
    } catch {
      if (op === operation) error = 'Could not load settings.';
    } finally {
      if (op === operation) busy = false;
    }
  }
  async function toggle(kind: keyof typeof labels) {
    busy = true;
    saved = false;
    const next = { ...selected, [kind]: !selected[kind] };
    try {
      await saveTypes(next);
      selected = next;
      saved = true;
    } catch { error = 'Could not save search defaults.'; }
    finally { busy = false; }
  }
  onMount(() => { void read(); return () => operation.cancel(); });
</script>

<h1>Settings</h1>
<div class="settings">
  <section class="plate profile">
    <Icon name="profile" size={36} />
    <div><h2>{account.view.me?.name || 'Profile'}</h2><span>{account.view.shared_history ? 'Household watch history and playback' : 'Personal watch history and playback'}</span></div>
    {#if account.view.me?.admin}
      <button data-entry aria-haspopup="dialog" onclick={() => goto(page.url.href, { shallow: true, state: { profile: true } })}>Jellyfin profile</button>
    {/if}
    <button onclick={account.logout}>Sign out</button>
  </section>
  <Household {account} />
  <section class="plate">
    <h2><Icon name="search" />Search defaults</h2>
    <p>Choose at least one title type for new searches on this device.</p>
    {#if error}
      <p role="alert">{error}</p><button onclick={read}>Retry</button>
    {:else if available.length}
      {#each available as kind}
        <label><input type="checkbox" checked={selected[kind]}
          disabled={busy || (selected[kind] && available.filter(key => selected[key]).length === 1)}
          onchange={() => toggle(kind)} />{labels[kind]}</label>
      {/each}
      <span role="status">{saved ? 'Search defaults updated.' : ''}</span>
    {:else if busy}<Waiting shape="rows" label="Loading settings…" />
    {:else}<p>No search types available.</p>{/if}
  </section>
  <a class="button" href="/maintenance"><Icon name="libraries" size={30}/><span><strong>Libraries</strong>{account && !account.view.me?.admin ? 'Library sync status' : 'Connected servers, artwork and syncs'}</span><Icon name="right"/></a>
</div>

<style>
  h1 { margin: 1.25rem 0 1.75rem; font-size: clamp(2rem, 4vw, 2.625rem); }
  .settings { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr)); gap: var(--gap); align-items: start; }
  .profile { grid-column: 1 / -1; flex-wrap: wrap; }
  .profile, .button, h2, label { display: flex; align-items: center; gap: 1rem; }
  .profile div, .button span { flex: 1; }
  .plate, .button { padding: clamp(1rem, 2vw, 1.5rem); border-radius: 10px; }
  .button { justify-content: start; text-align: left; min-height: 8rem; }
  h2, strong { display: flex; margin: 0 0 .4rem; font-size: 1.2rem; color: var(--text); }
  label { min-height: var(--button-height); }
  p, span { font-size: 1rem; color: var(--muted); }
</style>
