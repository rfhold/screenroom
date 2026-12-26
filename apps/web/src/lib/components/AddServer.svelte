<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { remoteKey } from '../core/remote';
  import type { OperatorClient, OperatorConnectionDiscovery, OperatorSaveConnectionRequest, OperatorSavedConnection, OperatorFailure } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import { newOperatorClient, ReadOwner } from '../core/operator';
  import { OwnedReads } from '../core/owned-reads';
  import { SessionAction, operatorError } from '../core/operator-state';
  import { selectionError, connectionUrlError } from '../core/connection-selection';
  import { webConfig } from '../core/config';
  let { first, onSaved }: {first:boolean;onSaved:(result:OperatorSavedConnection)=>void} = $props();
  let client:OperatorClient|undefined, reads:OwnedReads|undefined;
  const owner = new ReadOwner();
  const { user_id: localUser } = webConfig();
  const configuredUser = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(localUser);
  let opened = $state(false), url = $state(''), key = $state(''), discovery = $state<OperatorConnectionDiscovery|null>(null), profile = $state(''), libraries = $state<string[]>([]);
  let busy = $state(false), error = $state(''), notice = $state(''), pending = $state<SessionAction<OperatorSaveConnectionRequest>|null>(null), uncertain = $state(false);
  const validation = $derived(selectionError(discovery,profile,libraries));
  let addServer: HTMLButtonElement;
  let setup = $state<HTMLDivElement>();
  async function openSetup() {
    opened = true;
    notice = '';
    await tick();
    setup?.focus();
  }
  const request = <T,>(start:()=>Promise<T>) => reads ? reads.read(start) : Promise.reject(new Error('Unavailable'));
  function invalidate() { owner.reset(); client?.cancel_all(); discovery = null; profile = ''; libraries = []; error = ''; busy = false; }
  function cancel() { const pendingSave = !!pending; invalidate(); pending = null; uncertain = false; key = ''; url = ''; opened = false; notice = pendingSave ? 'Setup closed. If the server was saved, it appears here shortly.' : ''; void tick().then(() => addServer.focus()); }
  async function connect() {
    if (!client || busy || pending || !configuredUser) return;
    error = connectionUrlError(url); if (error) return;
    if (!key.trim()) { error = 'Enter an administrator API key.'; return; }
    invalidate(); const ticket = owner.ticket(), api = client, body = {base_url:url.trim(),api_key:key}; busy = true; notice = '';
    try { const result = await request(() => api.discover_connection(body)); if (ticket.current()) { discovery = result; profile = ''; libraries = []; } }
    catch(e) { if (ticket.current()) error = operatorError(e); }
    finally {
      if (ticket.current()) {
        busy = false;
        await tick();
        // The pressed button was disabled meanwhile, which drops focus.
        if (document.activeElement === document.body) setup?.querySelector<HTMLElement>(discovery ? 'select' : '[type="submit"]')?.focus();
      }
    }
  }
  async function save() {
    if (!client || busy || pending || validation || !discovery || !configuredUser) return;
    pending = new SessionAction({request_id:crypto.randomUUID(),base_url:url.trim(),api_key:key,server_id:discovery.server.id,profile_id:profile,library_ids:[...libraries],local_user_id:localUser,refresh:true});
    await send();
  }
  async function send() {
    if (!client || !pending || busy) return;
    const action = pending, ticket = owner.ticket(), api = client; busy = true; error = ''; notice = ''; uncertain = false;
    try { const result = await action.send(body => request(() => api.save_connection(body))); if (!ticket.current() || !result) return; pending = null; key = ''; discovery = null; profile = ''; libraries = []; opened = false; void tick().then(() => addServer.focus()); onSaved(result); }
    catch(e) { if (ticket.current()) { uncertain = (e as OperatorFailure).ambiguous !== false; if (!uncertain) pending = null; error = uncertain ? 'Could not confirm the save. You can safely try again.' : operatorError(e); } }
    finally {
      if (ticket.current()) {
        busy = false;
        await tick();
        if (opened && document.activeElement === document.body) setup?.querySelector<HTMLElement>('.actions button:enabled')?.focus();
      }
    }
  }
  onMount(() => {
    let disposed = false;
    void newOperatorClient().then(api => { if (disposed) { api.free(); return; } client = api; reads = new OwnedReads(api); }).catch(e => error = operatorError(e));
    return () => { disposed = true; owner.reset(); pending = null; key = ''; discovery = null; reads?.dispose(); };
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions (Back closes the setup.) -->
<div class="add" class:first onkeydown={event => { if (opened && !event.repeat && remoteKey(event) === 'Back') { event.preventDefault(); cancel(); } }}>
  <button data-entry={first ? '' : undefined} bind:this={addServer} class:primary={first} aria-expanded={opened} onclick={openSetup}>Add server</button>
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if opened}<div class="setup plate" role="region" tabindex="-1" bind:this={setup} aria-labelledby="setup-title"><h2 id="setup-title">Add Jellyfin server</h2>
    {#if !configuredUser}<p role="alert">This installation has no local user, so a server cannot be added. Set VITE_SCREENROOM_USER_ID first.</p>{/if}
    <form onsubmit={e => {e.preventDefault();void connect();}}>
      <label>Server URL<input type="url" autocomplete="off" spellcheck="false" value={url} oninput={e => {url = e.currentTarget.value; invalidate();}} disabled={!!pending} placeholder="https://jellyfin.example.org" required /></label>
      <p>Screenroom’s server must be able to reach this address. In a container, localhost means that container.</p>
      {#if url.trim().startsWith('http:')}<p class="warning">HTTP is not encrypted. Use it only on a network you trust.</p>{/if}
      <label>Administrator API key<input type="password" autocomplete="off" spellcheck="false" value={key} oninput={e => {key = e.currentTarget.value; invalidate();}} disabled={!!pending} required /></label>
      <p>Create one in the Jellyfin dashboard. It is stored on Screenroom’s server, never in this browser.</p>
      <button type="submit" class:primary={!discovery} disabled={busy || !!pending || !configuredUser}>{busy && !pending ? 'Connecting…' : 'Connect'}</button>
    </form>
    {#if discovery}<div class="selection"><h3>{discovery.server.name} <span>Jellyfin {discovery.server.version}</span></h3>
      <label>Jellyfin profile<select bind:value={profile} disabled={busy || !!pending}><option value="">Choose a profile</option>{#each discovery.profiles as p}<option value={p.id}>{p.name}{p.hidden ? ' · hidden in Jellyfin' : ''}</option>{/each}</select></label>
      <p>Screenroom reads titles as this profile and uses its watch history.</p>
      <fieldset disabled={busy || !!pending}><legend>Libraries</legend>{#each discovery.libraries as library}<label class="check"><input type="checkbox" bind:group={libraries} value={library.id} disabled={!library.supported || library.kind === 'unsupported'} /><span>{library.name}<small>{library.kind}{!library.supported || library.kind === 'unsupported' ? ' · unsupported' : ''}</small></span></label>{/each}</fieldset>
      {#if validation}<p role="status">{validation}</p>{/if}
    </div>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="actions">
      {#if uncertain}<button class="primary" onclick={send} disabled={busy}>Retry save</button>
      {:else if discovery}<button class="primary" onclick={save} disabled={busy || !!pending || !!validation || !configuredUser}>{pending ? 'Saving…' : 'Save'}</button>{/if}
      <button onclick={cancel}>Cancel setup</button>
    </div>
  </div>{/if}
</div>

<style>
  .add { display: grid; justify-items: end; gap: .75rem; }
  .first { justify-items: center; }
  p, small, h3 span { color: var(--muted); font-size: .9375rem; }
  p { margin: .375rem 0; }
  h2 { margin: 0; }
  h3 { font-size: 1.0625rem; margin: 1.5rem 0 0; }
  h3 span { font-weight: 400; }
  label { display: grid; gap: .5rem; margin-top: 1rem; }
  input:not([type=checkbox]), select { width: 100%; background: var(--background); }
  .setup { justify-self: center; width: min(100%, 44rem); padding: clamp(1rem, 2vw, 1.5rem); text-align: start; }
  form button { margin-top: .75rem; }
  fieldset { border: 0; padding: 0; min-width: 0; margin: 1.25rem 0 0; }
  legend { font-weight: 500; }
  .check { display: flex; align-items: center; gap: .75rem; min-height: 44px; margin: .25rem 0; }
  small { display: block; }
  .warning { color: var(--partial); }
  [role=alert] { color: var(--problem); }
  .actions { display: flex; flex-wrap: wrap; gap: .75rem; margin-top: 1.25rem; }
</style>
