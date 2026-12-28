<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Player from './Player.svelte';
  import DotText from './DotText.svelte';
  import { newClient } from '../core/client';
  import { registerPlayback } from '../core/playback-lifecycle';
  import { moveFocus, remoteKey, selectControl } from '../core/remote';
  import type { Item } from '../core/models';
  import type { SourceLibraryScope, Item as CoreItem } from '../../../../../target/client-core/wasm/screenroom_client_core';
  let { itemId, title, context, onClose, onNext, hint, beginning = false, advanced = false, autoplay = true }: {
    autoplay?: boolean;
    itemId: string; title: string; context: SourceLibraryScope; onClose: () => void; beginning?: boolean;
    hint?: Item; onNext?: (next: CoreItem) => void; advanced?: boolean;
  } = $props();
  let screen: HTMLDialogElement;
  let viewport: HTMLDivElement;
  let player = $state<ReturnType<typeof Player>>();
  export function report() { return closing || ended ? undefined : player?.report(); }
  export function control(operation: string, position: number) {
    if (operation === 'stop') close();
    else player?.control(operation, position);
  }
  let closing = false;
  let revoked = false;
  let finishing = false;
  let ended = $state(false);
  let next = $state<CoreItem | null>();
  let failure = $state(false);
  let finalStatus = $state('');
  let remaining = $state(10);
  let timer: ReturnType<typeof setInterval> | undefined;
  let cancelRequest: (() => void) | undefined;
  let backgrounded = false;
  function stopTimer() { clearInterval(timer); timer = undefined; }
  function hide() {
    if (finishing || ended) {
      backgrounded = true;
      stopTimer();
      remaining = 0;
    }
  }
  function visibility() { if (document.hidden) hide(); }
  function startNext() {
    if (closing || !next || !onNext || document.hidden) return;
    stopTimer();
    closing = true;
    onNext(next);
  }
  async function prefetch() {
    failure = false;
    try {
      const c = await newClient();
      if (closing || revoked) { c.free(); return; }
      cancelRequest = () => c.cancel_all();
      try {
        const value = await c.next_episode(itemId, context, undefined);
        if (closing || revoked) return;
        next = value ?? null;
      } finally { cancelRequest = undefined; c.free(); }
    } catch { if (!closing && !revoked) failure = true; }
    if (ended) await showNext();
  }
  async function showNext() {
    if (closing || !ended) return;
    if (next === null) { close(); return; }
    await tick();
    if (closing) return;
    viewport.querySelector<HTMLButtonElement>('[data-next-action]')?.focus({ preventScroll: true });
    if (!next || backgrounded || document.hidden || timer || !autoplay) return;
    timer = setInterval(() => {
      if (document.hidden) hide();
      else if (!autoplay) stopTimer();
      else if (--remaining <= 0) startNext();
    }, 1000);
  }
  function complete(status: string) {
    if (closing) return;
    finalStatus = status;
    ended = true;
    visibility();
    void showNext();
  }
  function keys(event: KeyboardEvent) {
    if (!ended || event.defaultPrevented) return;
    const key = remoteKey(event);
    if (key === 'Back' || key === 'MediaStop') { event.preventDefault(); close(); }
    else if (key?.startsWith('Arrow') && moveFocus(key, viewport)) event.preventDefault();
    else if (selectControl(key, document.activeElement)) event.preventDefault();
  }
  let fullscreen = $state(false);
  let fullscreenSupported = $state(false);
  let fullscreenError = $state('');
  function close() {
    if (closing) return;
    closing = true;
    stopTimer();
    cancelRequest?.();
    onClose();
  }
  async function toggleFullscreen() {
    try {
      fullscreenError = '';
      if (document.fullscreenElement === viewport) await document.exitFullscreen();
      else await viewport.requestFullscreen();
    } catch { fullscreenError = 'Fullscreen is unavailable. You can keep watching here.'; }
  }
  onMount(() => {
    const revoke = registerPlayback(() => {
      revoked = true;
      if (ended || finishing) close();
      else cancelRequest?.();
    });
    if (hint?.kind === 'Episode' && onNext) void prefetch();
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const overflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    fullscreenSupported = !!document.fullscreenEnabled && typeof viewport.requestFullscreen === 'function';
    const changed = () => { fullscreen = document.fullscreenElement === viewport; };
    document.addEventListener('fullscreenchange', changed);
    screen.showModal();
    viewport.querySelector<HTMLButtonElement>('[data-player-back]')?.focus({ preventScroll: true });
    return () => {
      closing = true;
      stopTimer();
      cancelRequest?.();
      revoke();
      document.removeEventListener('fullscreenchange', changed);
      if (document.fullscreenElement === viewport) void document.exitFullscreen().catch(() => {});
      screen.close();
      document.body.style.overflow = overflow;
      if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
    };
  });
</script>

<svelte:window onkeydown={keys} onpagehide={hide} />
<svelte:document onvisibilitychange={visibility} />
<dialog bind:this={screen} aria-label={`${title} playback`} oncancel={event => {
  event.preventDefault();
  if (ended) { close(); return; }
  if (player?.dismissMenu()) return;
  if (document.fullscreenElement === viewport) { void document.exitFullscreen(); return; }
  close();
}}>
  <div class="viewport" bind:this={viewport}>
  {#if fullscreenError}<p role="status">{fullscreenError}</p>{/if}
  {#if ended}
    <div class="next">
      <h2>Next episode</h2>
      {#if next}
        <h1>{next.title}</h1>
        <p>{next.subtitle}</p>
        {#if autoplay && remaining}<div>Playing in <DotText text={String(remaining)} height={1.25}/> seconds</div>{/if}
        <button class="primary" data-next-action onclick={startNext}>Play now</button>
      {:else if failure}
        <p role="alert">Could not load the next episode.</p>
        <button data-next-action onclick={prefetch}>Retry</button>
      {:else}
        <p role="status">Looking for the next episode…</p>
      {/if}
      <button data-next-action onclick={close}>Back to season</button>
      <p role="status">{finalStatus}</p>
    </div>
  {:else}
    <Player bind:this={player} {itemId} {title} {context} {beginning} {hint} {advanced}
      onFinishing={() => { finishing = true; visibility(); }}
      onComplete={hint?.kind === 'Episode' && onNext ? complete : undefined}
      onClose={close} {fullscreen} {fullscreenSupported} onFullscreen={toggleFullscreen} />
  {/if}
  </div>
</dialog>

<style>
  dialog { position: fixed; inset: 0; width: 100%; max-width: none; height: 100dvh; max-height: none; margin: 0; padding: 0; border: 0; box-sizing: border-box; background: #000; color: var(--text, #f2f2f2); font-family: inherit; overflow: hidden; }
  dialog[open] { display: flex; flex-direction: column; }
  .viewport { position: relative; display: flex; flex-direction: column; width: 100%; height: 100%; min-height: 0; background: #000; }
  dialog::backdrop { background: #000; }
  .next { margin: auto; display: grid; gap: 1rem; text-align: center; max-width: 40rem; padding: max(2rem, env(safe-area-inset-bottom)); overflow: auto; overflow-wrap: anywhere; }
  .next h2, .next p { color: var(--soft); margin: 0; }
  .viewport > p { position: absolute; z-index: 4; top: 80px; margin: 0 20px; padding: 12px; border-radius: 8px; background: var(--surface, #09090b); border: 1px solid var(--border, #1c1d20); color: var(--soft, #c4c7cd); font-size: .9375rem; }
</style>
