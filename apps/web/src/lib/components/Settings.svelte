<script lang="ts">
  import { onMount } from 'svelte';
  import { client } from '../core/client';
  import { defaultTypes, loadTypes, saveTypes } from '../core/search';
  import { MetadataOperation } from '../core/operation.mjs';
  import Icon from './Icon.svelte';
  import Sheet from './Sheet.svelte';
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
  let searchOpen = $state(false);
  let timeout: ReturnType<typeof setTimeout>;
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
      clearTimeout(timeout);
      timeout = setTimeout(() => saved = false, 3000);
    } catch { error = 'Could not save search defaults.'; }
    finally { busy = false; }
  }
  onMount(() => { void read(); return () => { clearTimeout(timeout); operation.cancel(); }; });
</script>

<h1>Settings</h1>
<div class="settings">
  <Household {account} />
  <button class="button" aria-haspopup="dialog" onclick={() => searchOpen = true}>
    <Icon name="search" size={30} /><span><strong>Search defaults</strong>{available.filter(kind => selected[kind]).map(kind => labels[kind]).join(', ') || 'Title types on this device'}</span><Icon name="right"/>
  </button>
  {#if searchOpen}
  <Sheet title="Search defaults" close={() => searchOpen = false}>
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
  </Sheet>
  {/if}
  <a class="button" href="/maintenance"><Icon name="libraries" size={30}/><span><strong>Libraries</strong>{account && !account.view.me?.admin ? 'Library sync status' : 'Connected servers, artwork and syncs'}</span><Icon name="right"/></a>
</div>

<style>
  h1 { margin: 1.25rem 0 1.75rem; font-size: clamp(2rem, 4vw, 2.625rem); }
  .settings { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 21rem), 1fr)); gap: var(--gap); max-width: 74rem; }
  .button, label { display: flex; align-items: center; gap: 1rem; }
  .button span { flex: 1; min-width: 0; }
  .button { padding: 1.25rem; border-radius: 10px; justify-content: start; text-align: left; min-height: 7rem; }
  strong { display: block; margin-bottom: .4rem; font-size: 1.2rem; color: var(--text); }
  label { min-height: var(--button-height); }
  p, span { font-size: 1rem; color: var(--muted); }
</style>
