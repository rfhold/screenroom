<script lang="ts">
  import { onMount } from 'svelte';
  import { beforeNavigate, goto } from '$app/navigation';
  import { encode } from 'uqr';
  import { clearPair, deviceCode, pendingPair, pairingLink, receivePair } from '../core/pairing';
  import { page } from '$app/state';
  import { changeSession, newClient } from '../core/client';
  import { configuredServer } from '../core/config';
  import { manage, passkey, signIn, type Account } from '../core/account';
  import type { Client, SignInResult, AccountView } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import Home from './Home.svelte';
  import PlayerIcon from './PlayerIcon.svelte';
  import Waiting from './Waiting.svelte';

  const server = configuredServer();
  const verifierKey = `screenroom.signin:${server.endpoint}`;
  const pairKey = `${verifierKey}:pair`;
  const abort = new AbortController();
  let status = $state<SignInResult>();
  let account = $state<Account>();
  let busy = $state(false);
  let error = $state('');
  let name = $state('');
  let code = $state('');
  let entering = $state(false);
  let pair = $state<SignInResult>();
  const link = $derived(pair && pairingLink(pair.url, pair.code));
  function drawCode(canvas: HTMLCanvasElement, content: string) {
    const { data, size } = encode(content, { border: 4, ecc: 'M' });
    const context = canvas.getContext('2d');
    if (!context) { canvas.hidden = true; return; }
    canvas.width = canvas.height = size * 8;
    context.fillStyle = '#fff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.fillStyle = '#000';
    data.forEach((row, y) => row.forEach((dark, x) => {
      if (dark) context.fillRect(x * 8, y * 8, 8, 8);
    }));
  }
  let auth: Client;
  let principal = '', token = '';
  let revision = $state(0);
  let polling: ReturnType<typeof setTimeout>;
  let expires = 0;
  let callback = '';
  let closing = false;

  function discardPair() {
    clearPair();
    try { sessionStorage.removeItem(pairKey); } catch { /* Storage may be disabled. */ }
  }

  function reviewPair(url: URL) {
    entering = false;
    clearTimeout(polling);
    pair = undefined;
    receivePair(url);
    void goto(account ? '/settings' : '/signin', { replace: true });
  }
  beforeNavigate(navigation => {
    const url = navigation.to?.url;
    if (!url || url.origin !== location.origin || url.pathname !== '/signin' || url.search || !url.hash.startsWith('#pair=')) return;
    navigation.cancel();
    reviewPair(url);
  });

  function update(next: AccountView) {
    if (closing || abort.signal.aborted || next.me?.id !== principal) return;
    const previous = account?.view;
    const shared = next.shared_history ? next.shared_user_id : '';
    if (!previous || previous.shared_history !== next.shared_history || previous.me?.household_id !== next.me?.household_id ||
        previous.me?.admin !== next.me?.admin || previous.me?.manager !== next.me?.manager ||
        previous.shared_user_id !== next.shared_user_id ||
        previous.profile_revision !== next.profile_revision) {
      changeSession(principal, token, shared);
      revision++;
    }
    account = { view: next, update, logout: () => void exit(true) };
  }
  async function exit(revoke: boolean) {
    if (closing) return;
    closing = true;
    discardPair();
    const api = revoke ? newClient(4000) : null;
    account = undefined;
    status = undefined;
    busy = true;
    principal = token = code = name = '';
    changeSession();
    try {
      if (api) {
        const signedIn = await api;
        try { await signIn(signedIn, 'logout'); }
        finally { signedIn.free(); }
      }
      error = revoke ? '' : 'Your session ended. Please sign in again.';
    } catch { error = 'Signed out here. Server revocation is unconfirmed.'; }
    await goto('/signin', { replace: true });
    closing = busy = false;
    await start(true);
  }
  async function accept(result: SignInResult) {
    if (abort.signal.aborted || !result.token || !result.user_id) throw new Error();
    const api = auth.withSession(result.user_id, result.token);
    try {
      const view = await manage(api, 'view');
      if (abort.signal.aborted || !view.me || view.me.id !== result.user_id) throw new Error();
      if (page.url.pathname === '/signin' || $pendingPair) await goto('/settings', { replace: true });
      principal = result.user_id;
      token = result.token;
      pair = undefined;
      code = name = '';
      status = undefined;
      update(view);
    } finally { api.free(); }
  }
  async function start(preserve = false) {
    if (busy) return;
    busy = true;
    if (!preserve) error = '';
    try {
      auth ??= await newClient();
      const result = await signIn(auth, 'status');
      if (!['local', 'passkey', 'oidc'].includes(result.mode)) throw new Error();
      status = result;
      if (callback) {
        const credential = callback;
        callback = '';
        const transaction = sessionStorage.getItem(verifierKey);
        sessionStorage.removeItem(verifierKey);
        if (!transaction || result.mode !== 'oidc') throw new Error();
        await accept(await signIn(auth, 'finish', { transaction, credential }));
      }
    } catch { error = status ? 'Sign-in failed. Start again.' : 'Could not check sign-in requirements.'; }
    finally { busy = false; }
  }
  async function poll() {
    const current = pair;
    if (!current || abort.signal.aborted) return;
    try {
      if (Date.now() >= expires) throw new Error();
      if (!document.hidden) {
        const result = await signIn(auth, 'poll', { transaction: current.transaction });
        if (current !== pair) return;
        if (result.token) {
          busy = true;
          try { await accept(result); } finally { busy = false; }
          return;
        }
      }
      polling = setTimeout(poll, 3000);
    } catch {
      if (current === pair) { pair = undefined; error = 'Pairing expired or failed. Request a new code.'; }
    }
  }
  async function run(operation: string, input = '') {
    if (busy || !status) return;
    busy = true;
    error = '';
    try {
      const result = await signIn(auth, operation, { name: operation === 'pair' ? 'Web browser' : name.trim(), code: input.trim() });
      code = '';
      if (operation === 'pair') {
        discardPair();
        expires = Date.now() + result.expires_in * 1000;
        pair = result;
        polling = setTimeout(poll, 3000);
      } else if (status.mode === 'oidc') {
        const url = new URL(result.url);
        if (url.protocol !== 'https:' || !result.transaction) throw new Error();
        sessionStorage.setItem(verifierKey, result.transaction);
        if ($pendingPair) sessionStorage.setItem(pairKey, JSON.stringify($pendingPair));
        else sessionStorage.removeItem(pairKey);
        location.assign(url);
      } else if (status.mode === 'passkey') {
        const credential = await passkey(result.options, operation === 'register', abort.signal);
        await accept(await signIn(auth, 'finish', { credential, transaction: result.transaction }));
      } else await accept(result);
    } catch { error = 'Could not complete sign-in. Check your details and try again.'; }
    finally { busy = false; }
  }
  onMount(() => {
    window.addEventListener('hashchange', () => {
      if (location.pathname === '/signin' && location.hash.startsWith('#pair=')) reviewPair(new URL(location.href));
    }, { signal: abort.signal });
    if (page.url.pathname === '/signin' && page.url.search) {
      try {
        const saved = sessionStorage.getItem(pairKey);
        sessionStorage.removeItem(pairKey);
        if (saved) {
          const { code, expires } = JSON.parse(saved);
          if (typeof code === 'string' && typeof expires === 'number') {
            receivePair(new URL(`/signin#pair=${code}`, location.origin), expires);
          }
        }
      } catch { clearPair(); }
      callback = page.url.search;
      void goto('/signin', { replace: true }).then(() => start());
    } else void start();
    return () => { abort.abort(); clearTimeout(polling); auth?.cancel_all(); changeSession(); };
  });
</script>

{#if account}
  {#key revision}<Home {account} expired={() => void exit(false)} />{/key}
{:else}
  <main class="plate" aria-busy={busy}>
    <h1><PlayerIcon name="play" />Screenroom</h1>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if pair}
      <h2>Sign in on another device</h2>
      {#if link}<canvas use:drawCode={link} aria-label="Scan to sign in and review the device code"></canvas>{/if}
      <p>{link ? 'Scan the QR code or open' : 'Open'} {pair.url} on another device. Choose Enter a device code. If signed in, go to Settings → Devices.</p>
      <strong>{pair.code}</strong>
      <button disabled={busy} onclick={() => { clearTimeout(polling); pair = undefined; }}>Cancel</button>
    {:else if entering}
      <h2>Enter a device code</h2>
      <form onsubmit={event => {
        event.preventDefault();
        const value = deviceCode(String(new FormData(event.currentTarget).get('device') ?? ''));
        if (!value) { error = 'Enter the eight characters shown on your device.'; return; }
        reviewPair(new URL(`/signin#pair=${value}`, location.origin));
        error = '';
      }}>
        <p>Enter the code on the screen you want to sign in. You’ll confirm it after signing in here.</p>
        <label>Device code<input required name="device" placeholder="XXXX-XXXX" autocomplete="off" autocapitalize="characters" /></label>
        <button class="primary">Continue</button>
        <button type="button" onclick={() => { entering = false; error = ''; }}>Cancel</button>
      </form>
    {:else if status}
      {#if $pendingPair}
        <p>Sign in to review device code <b>{$pendingPair.code}</b>.</p>
        <button onclick={discardPair}>Cancel pairing</button>
      {:else if !status.needs_admin}
        <button disabled={busy} onclick={() => { entering = true; error = ''; }}>Enter a device code</button>
      {/if}
      <h2>{status.needs_admin ? 'Create the first administrator' : status.mode === 'local' ? 'Choose a user' : 'Sign in'}</h2>
      {#if status.mode === 'local'}
        {#each status.users as user}
          <button data-local-user disabled={busy} onclick={() => run('select', user.id)}>{user.display_name}</button>
        {/each}
      {:else if status.mode === 'passkey' && !status.needs_admin}
        <button class="primary" disabled={busy} onclick={() => run('login')}>Sign in with a passkey</button>
      {/if}
      <form onsubmit={event => { event.preventDefault(); void run(status?.mode === 'oidc' ? 'login' : 'register', code); }}>
        {#if status.mode !== 'oidc'}
          {#if !status.needs_admin}<h3>Join by invitation</h3>{/if}
          <label>Display name<input required maxlength="100" bind:value={name}/></label>
        {/if}
        <label>{status.needs_admin ? 'Administrator claim code' : status.mode === 'oidc' ? 'Invitation code (optional)' : 'Invitation code'}
          <input type="password" autocomplete="off" required={status.needs_admin || status.mode !== 'oidc'} bind:value={code}/>
        </label>
        <button disabled={busy}>{status.mode === 'oidc' ? 'Sign in with your provider' : status.mode === 'passkey' ? 'Create a passkey' : 'Create account'}</button>
      </form>
      {#if !status.needs_admin && !$pendingPair}<button disabled={busy} onclick={() => run('pair')}>Get a device code for this browser</button>{/if}
    {:else if busy}<Waiting shape="rows" label="Checking sign-in…" />
    {:else}<button onclick={() => start()}>Retry</button>{/if}
  </main>
{/if}

<style>
  main, form, label { display: grid; gap: 1rem; }
  main { width: min(92%, 26rem); margin: 9vh auto; padding: 1.5rem; overflow-wrap: anywhere; }
  h1 { display: flex; align-items: center; gap: .75rem; font-size: 1.5rem; }
  h2, h3, p { margin: 0; }
  canvas { width: min(100%, 16rem); justify-self: center; image-rendering: pixelated; }
  strong { font-size: 2rem; letter-spacing: .1em; text-align: center; }
  label { gap: .5rem; }
  input { min-width: 0; width: 100%; }
</style>
