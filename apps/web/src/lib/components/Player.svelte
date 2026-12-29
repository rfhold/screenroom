<script lang="ts">
  import Hls from 'hls.js';
  import { flushSync, onMount, tick } from 'svelte';
  import { client, newClient, records } from '../core/client';
  import { webConfig } from '../core/config';
  import { Playback, mediaURL, seconds } from '../core/playback';
  import { registerPlayback } from '../core/playback-lifecycle';
  import { focusControl, moveFocus, remoteKey, selectControl } from '../core/remote';
  import { observeFirstFrame } from '../core/telemetry';
  import PlayerIcon from './PlayerIcon.svelte';
  import DotText from './DotText.svelte';
  import type { SourceLibraryScope, PlaybackTransport, PlaybackSession } from '../../../../../target/client-core/wasm/screenroom_client_core';
  import type { Item } from '../core/models';
  let { itemId, title, context, onClose, beginning = false, fullscreen = false, fullscreenSupported = false, onFullscreen, hint, onComplete, onFinishing, advanced = false }: {
    itemId: string; title: string; context: SourceLibraryScope; onClose: () => void; beginning?: boolean;
    fullscreen?: boolean; fullscreenSupported?: boolean; onFullscreen?: () => void; hint?: Item; onComplete?: (status: string) => void; onFinishing?: () => void; advanced?: boolean;
  } = $props();
  let video: HTMLVideoElement;
  let playback = $state<Playback>();
  let session = $state<PlaybackSession | null>(null);
  let size = $state('fit');
  let captions = $state('');
  let trackElement = $state<HTMLTrackElement>();
  $effect(() => {
    const element = trackElement;
    if (!element) return;
    const track = element.track;
    track.mode = size === 'fit' ? 'showing' : 'hidden';
    function update() {
      captions = Array.from(track.activeCues ?? [], cue =>
        cue instanceof VTTCue ? cue.getCueAsHTML().textContent : '').join('\n');
    }
    update();
    track.addEventListener('cuechange', update);
    return () => { track.removeEventListener('cuechange', update); captions = ''; };
  });
  export function report() {
    if (!session?.transport || finishing || blocked) return;
    const millis = (time: number) => Number.isFinite(time) ? Math.min(4294967295, Math.max(0, Math.round(time * 1000))) : 0;
    return { session_id: session.session_id, item_id: itemId, title, state: paused ? 'paused' : 'playing',
      position_ms: millis(duration > 0 ? Math.min(logicalTime, duration) : logicalTime), duration_ms: millis(duration) };
  }
  type Pending = { sessionId: string; expires: number };
  let pendingPlay = $state<Pending & { pause: boolean }>();
  let pendingSeek = $state<Pending & { seconds: number }>();
  function current(command: Pending) {
    return !document.hidden && !finishing && !blocked && !playback?.closed &&
      command.sessionId === session?.session_id && performance.now() < command.expires;
  }
  export function control(operation: string, position: number) {
    if (!session?.transport || document.hidden || finishing || blocked) return;
    const command = { sessionId: session.session_id, expires: performance.now() + 15000 };
    if (operation === 'pause' || operation === 'resume') pendingPlay = { ...command, pause: operation === 'pause' };
    if (operation === 'seek') pendingSeek = { ...command, seconds: position / 1000 };
  }
  $effect(() => {
    if (pendingSeek && !current(pendingSeek)) pendingSeek = undefined;
    if (pendingPlay && !current(pendingPlay)) pendingPlay = undefined;
    if (scrubbing || !positioned || busy || !session?.transport) return;
    if (pendingSeek && duration && (ready || video.readyState >= 1)) {
      const target = pendingSeek.seconds;
      pendingSeek = undefined;
      seekPosition(target);
    }
    if (pendingPlay && !finishing && (pendingPlay.pause || !playDisabled)) {
      const pause = pendingPlay.pause;
      pendingPlay = undefined;
      if (pause && !video.paused) video.pause();
      if (!pause && video.paused) startVideo();
    }
  });
  let status = $state('');
  let busy = $state(true);
  let autoplayBlocked = $state(false);
  let autoplayCancelled = false;
  function cancelAutoplay() {
    pendingPlay = pendingSeek = undefined;
    if (!advanced || playback?.started) return;
    autoplayCancelled = true;
    if (video && !video.paused) video.pause();
  }
  let restoredPaused = $state(false);
  let paused = $state(true);
  let muted = $state(false);
  let volume = $state(1);
  let audibleVolume = 1;
  let currentTime = $state(0);
  let mediaDuration = $state(0);
  let ready = $state(false);
  let blocked = $state(false);
  let detailsOpen = $state(false);
  let surface: HTMLElement;
  let settingsButton: HTMLButtonElement;
  let subtitlesButton = $state<HTMLButtonElement>();
  let subtitlesOnly = $state(false);
  let preview = $state<number>();
  let buffering = $state(false);
  let playButton: HTMLButtonElement;
  let muteButton: HTMLButtonElement;
  let volumeSlider: HTMLInputElement;
  let timeline: HTMLInputElement;
  let settingsPanel = $state<HTMLDivElement>();
  let idle = $state(false);
  let keyboardFocus = $state(false);
  let tabNavigation = false;
  let scrubbing = $state(false);
  let targetTime = $state(0);
  let scrubStart = 0;
  let wasPlaying = false;
  let frame = 0;
  let pendingPreview = false;
  let finishing = $state(false);
  let positioned = $state(false);
  let seeking = $state(false);
  let idleTimer: ReturnType<typeof setTimeout> | undefined;
  const controlsVisible = $derived(!idle || paused || busy || buffering || !ready || blocked || autoplayBlocked || detailsOpen || scrubbing || keyboardFocus);
  function reveal() {
    idle = false;
    clearTimeout(idleTimer);
    idleTimer = setTimeout(() => {
      if (surface?.querySelector('header')?.contains(document.activeElement) || surface?.querySelector('.controls')?.contains(document.activeElement)) {
        if (!paused && !busy && ready && !blocked && !autoplayBlocked && !detailsOpen && !scrubbing && !keyboardFocus) surface.focus({ preventScroll: true });
      }
      idle = true;
    }, 3000);
  }
  $effect(() => {
    if (paused || busy || buffering || !ready || blocked || autoplayBlocked || detailsOpen || scrubbing || keyboardFocus) {
      idle = false;
      clearTimeout(idleTimer);
    } else reveal();
    return () => clearTimeout(idleTimer);
  });
  export function dismissMenu() {
    if (!detailsOpen) return false;
    detailsOpen = false;
    (subtitlesOnly && subtitlesButton ? subtitlesButton : settingsButton)?.focus({ preventScroll: true });
    reveal();
    return true;
  }
  async function toggleSettings(subtitles = false) {
    if (subtitles === subtitlesOnly && dismissMenu()) return;
    subtitlesOnly = subtitles;
    detailsOpen = true;
    await tick();
    settingsPanel?.focus({ preventScroll: true });
  }
  function pointerDown(event: PointerEvent) {
    tabNavigation = false;
    keyboardFocus = false;
    reveal();
    if (detailsOpen && !settingsPanel?.contains(event.target as Node) && !settingsButton?.contains(event.target as Node) && !subtitlesButton?.contains(event.target as Node)) dismissMenu();
  }
  function keyDown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing) return;
    const key = remoteKey(event);
    const active = document.activeElement;
    const hidden = !controlsVisible;
    const adjusting = active instanceof HTMLInputElement && active.type === 'range' && (key === 'ArrowLeft' || key === 'ArrowRight');
    if (event.key === 'Tab') tabNavigation = true;
    else if (key === 'Select' || (key?.startsWith('Arrow') && !adjusting)) tabNavigation = false;
    keyboardFocus = tabNavigation && isChromeFocus(active);
    flushSync(reveal);
    if (!key) return;
    if (scrubbing) {
      if (key === 'Back') endScrub(false);
      else if (key === 'Enter' || key === 'Select') endScrub(true);
      else if (key === 'ArrowLeft' || key === 'ArrowRight') scrub(targetTime + (key === 'ArrowLeft' ? -10 : 10));
      else if (key === 'Tab') { endScrub(true); return; }
      event.preventDefault();
      return;
    }
    if (active === timeline && (key === 'Select' || key === 'Enter')) {
      event.preventDefault();
      if (!event.repeat) beginScrub();
      return;
    }
    if (hidden && (key === 'Enter' || key === 'Select')) {
      event.preventDefault();
      return;
    }
    if (key === 'Back') {
      event.preventDefault();
      if (event.repeat) return;
      const disclosure = settingsPanel?.querySelector('details[open]');
      if (disclosure instanceof HTMLDetailsElement) {
        disclosure.open = false;
        disclosure.querySelector('summary')?.focus();
      } else if (!dismissMenu()) {
        if (fullscreen) onFullscreen?.();
        else onClose();
      }
    } else if (key.startsWith('Arrow')) {
      if (!hidden) {
        if (active === surface && !playDisabled) focusControl(playButton);
        else if (active === timeline && (key === 'ArrowLeft' || key === 'ArrowRight')) {
          const step = Math.min(10, (duration - offset) / 10);
          seek(video.currentTime + offset + (key === 'ArrowRight' ? step : -step));
        }
        else if (active === timeline && key === 'ArrowDown') {
          focusControl(matchMedia('(max-width: 740px), (max-height: 480px)').matches ? muteButton : playButton);
        }
        else if (active === muteButton && key === 'ArrowDown' && volumeSlider.getClientRects().length) focusControl(volumeSlider);
        else if (active === volumeSlider && key === 'ArrowUp') focusControl(muteButton);
        else if (!moveFocus(key, settingsPanel ?? surface)) return;
      }
      event.preventDefault();
    } else if (event.repeat && (key === 'Enter' || key === 'Select' || key === ' ')) event.preventDefault();
    else if (active === surface && (key === 'Enter' || key === 'Select' || key === ' ')) {
      event.preventDefault();
      togglePlay();
    } else if (selectControl(key, active)) event.preventDefault();
    else if (key.startsWith('Media')) {
      switch (key) {
        case 'MediaPlayPause': if (!event.repeat) togglePlay(); break;
        case 'MediaPause': if (!paused) togglePlay(); break;
        case 'MediaPlay': if (paused) togglePlay(); break;
        case 'MediaFastForward': seek(logicalTime + 10); break;
        case 'MediaRewind': seek(logicalTime - 10); break;
        case 'MediaStop': if (!event.repeat) onClose(); break;
        default: return;
      }
      event.preventDefault();
    }
  }
  function isChromeFocus(target: EventTarget | null) {
    return target instanceof Node && !!(surface?.querySelector('header')?.contains(target) || surface?.querySelector('.controls')?.contains(target));
  }
  const offset = $derived(session?.transport ? seconds(session.transport.timeline_offset_ms) : 0);
  const duration = $derived(session?.transport?.duration_ms ? seconds(session.transport.duration_ms) : mediaDuration ? mediaDuration + offset : hint?.runtimeSeconds ?? 0);
  const percent = $derived(!beginning && hint?.progress && hint.progress < 100 ? hint.progress : 0);
  const initial = $derived(session?.transport?.start_position_ms ? seconds(session.transport.start_position_ms) : duration * percent / 100);
  const logicalTime = $derived(finishing ? duration : scrubbing ? targetTime : Math.min(duration || Infinity, Math.max(offset, positioned ? currentTime + offset : initial)));
  const played = $derived(duration > offset ? (logicalTime - offset) / (duration - offset) * 100 : percent);
  const canStart = $derived(ready || autoplayBlocked || restoredPaused);
  const playDisabled = $derived(!canStart || busy || blocked || !session?.transport);
  const disabled = $derived(!scrubbing && (!ready || playDisabled));
  const seekDisabled = $derived(!duration || (!scrubbing && (!positioned || busy || blocked || !session?.transport || (!ready && !seeking))));
  const unavailable = $derived(!finishing && !busy && (!session?.transport || blocked));
  function showTime(event: PointerEvent) {
    const box = timeline.getBoundingClientRect();
    preview = Math.min(1, Math.max(0, (event.clientX - box.left - 9.5) / Math.max(1, box.width - 19)));
  }
  function syncMedia() {
    seeking = video.seeking;
    currentTime = video.currentTime;
    mediaDuration = Number.isFinite(video.duration) ? video.duration : 0;
    paused = video.paused; muted = video.muted; volume = video.volume;
    if (volume > 0) audibleVolume = volume;
    ready = video.readyState >= 2 && (!!video.getAttribute('src') || !!hls);
    if (ready && !installing) positioned = true;
  }
  function formatTime(value: number) {
    const total = Math.max(0, Math.floor(value));
    const hours = Math.floor(total / 3600), minutes = Math.floor(total / 60) % 60;
    return `${hours ? `${hours}:` : ''}${String(hours ? minutes : Math.floor(total / 60)).padStart(hours ? 2 : 1, '0')}:${String(total % 60).padStart(2, '0')}`;
  }
  function startVideo() {
    const generation = mediaGeneration;
    autoplayBlocked = false;
    restoredPaused = false;
    void video.play().catch(error => {
      if (generation !== mediaGeneration || playback?.closed || error?.name === 'AbortError') return;
      autoplayBlocked = true;
    });
  }
  function togglePlay() {
    if (playDisabled) return;
    if (!video.paused) video.pause();
    else {
      if (document.activeElement === playButton) keyboardFocus = false;
      startVideo();
    }
  }
  function toggleMute() {
    if (disabled) return;
    if (video.muted || video.volume === 0) {
      if (video.volume === 0) video.volume = audibleVolume;
      video.muted = false;
    } else {
      audibleVolume = video.volume;
      video.muted = true;
    }
  }
  function setVolume(value: number) {
    if (value > 0) audibleVolume = value;
    video.volume = value;
    video.muted = false;
  }
  function seek(value: number) {
    if (!seekDisabled) seekPosition(value);
  }
  function seekPosition(value: number) {
    if (!Number.isFinite(value)) return;
    if (duration && value >= duration) { finish(); return; }
    const target = Math.max(offset, Math.min(duration, value)) - offset;
    if (Number.isSafeInteger(Math.round(target * 1000))) {
      video.currentTime = target;
      currentTime = video.currentTime;
    }
  }
  function finish() {
    if (!playback || playback.closed || finishing || installing || scrubbing) return;
    finishing = true;
    onFinishing?.();
    const owner = playback;
    owner.exit('ended', duration);
    void owner.settled().then(() => {
      if (onComplete) onComplete(owner.status);
      else onClose();
    });
  }
  function beginScrub() {
    if (seekDisabled || scrubbing) return;
    scrubStart = video.currentTime;
    targetTime = scrubStart + offset;
    wasPlaying = !video.paused;
    scrubbing = true;
    if (wasPlaying) video.pause();
  }
  function scrub(value: number) {
    if (!scrubbing) { seek(value); return; }
    targetTime = Math.max(offset, Math.min(duration, value));
    pendingPreview = true;
    if (frame || video.seeking) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      pendingPreview = false;
      const target = Math.max(0, Math.min(duration - .05, targetTime) - offset);
      if (video.fastSeek) video.fastSeek(target);
      else video.currentTime = target;
    });
  }
  function endScrub(commit: boolean) {
    if (!scrubbing) return;
    cancelAnimationFrame(frame);
    frame = 0;
    preview = undefined;
    scrubbing = false;
    if (commit && targetTime >= duration) { finish(); return; }
    video.currentTime = commit ? targetTime - offset : scrubStart;
    currentTime = video.currentTime;
    if (wasPlaying && !document.hidden) startVideo();
  }
  let hls: Hls | undefined;
  let installing = false;
  let mediaGeneration = 0;
  const { endpoint } = webConfig();
  function detach() {
    cancelAnimationFrame(frame);
    frame = 0;
    scrubbing = false;
    positioned = false;
    buffering = false;
    autoplayBlocked = false;
    restoredPaused = false;
    mediaGeneration++;
    installing = true;
    hls?.destroy(); hls = undefined;
    video.pause();
    video.removeAttribute('src');
    trackElement = undefined;
    video.querySelectorAll('track').forEach(track => track.remove());
    video.load();
    ready = false;
  }
  async function attach(transport: PlaybackTransport, next: PlaybackSession, restore?: { position_ms: string; paused: boolean }) {
    const generation = ++mediaGeneration;
    installing = true;
    video.crossOrigin = 'anonymous';
    video.setAttribute('referrerpolicy', 'no-referrer');
    const url = mediaURL(transport.media_url, endpoint, next);
    const start = seconds(restore?.position_ms ?? transport.start_position_ms) - seconds(transport.timeline_offset_ms);
    if (!Number.isFinite(start) || start < 0) throw new Error('Unsupported playback timeline.');
    const ready = () => {
      if (generation !== mediaGeneration || playback?.closed) return;
      video.currentTime = start;
      currentTime = start;
      positioned = true;
      installing = false;
      if (restore?.paused || (pendingPlay?.pause && current(pendingPlay))) {
        video.pause(); syncMedia(); restoredPaused = true; return;
      }
      if (advanced && (autoplayCancelled || document.hidden)) {
        video.pause();
        syncMedia();
        autoplayBlocked = true;
        return;
      }
      startVideo();
    };
    video.addEventListener('loadedmetadata', ready, { once: true });
    for (const track of next.tracks.filter(t => t.selected && t.available && t.subtitle_mode === 'webvtt' && t.media_url)) {
      const element = document.createElement('track');
      element.kind = 'subtitles'; element.label = track.display_name; element.srclang = track.language || 'und'; element.default = true;
      element.onload = () => {
        if (generation !== mediaGeneration) return;
        const offset = seconds(transport.timeline_offset_ms);
        for (const cue of Array.from(element.track.cues || [])) {
          if (cue.endTime <= offset) element.track.removeCue(cue);
          else {
            cue.startTime = Math.max(0, cue.startTime - offset); cue.endTime -= offset;
            if (cue instanceof VTTCue && cue.line === 'auto') {
              cue.snapToLines = false; cue.line = 75; cue.lineAlign = 'end';
            }
          }
        }
      };
      element.src = mediaURL(track.media_url!, endpoint, next);
      video.append(element);
      trackElement = element;
    }
    if (transport.mime_type === 'video/mp4' || video.canPlayType(transport.mime_type)) video.src = url;
    else if (Hls.isSupported()) {
      hls = new Hls({
        xhrSetup(xhr, resource) { mediaURL(resource, endpoint, next); xhr.withCredentials = false; },
        fetchSetup(context, init) { mediaURL(context.url, endpoint, next); return new Request(context.url, { ...init, credentials: 'omit', referrerPolicy: 'no-referrer', cache: 'no-store' }); },
      });
      hls.on(Hls.Events.ERROR, (_event, data) => {
        if (generation === mediaGeneration && data.fatal) void playback?.mediaError(data.type === Hls.ErrorTypes.NETWORK_ERROR);
      });
      hls.loadSource(url); hls.attachMedia(video);
    } else playback?.exit('unsupported_transport');
  }
  function updateView() {
    session = playback?.session ?? null; status = playback?.status ?? status; busy = playback?.busy ?? true;
    blocked = !!(playback?.blocked || playback?.closed);
  }
  onMount(() => {
    if (document.hidden) cancelAutoplay();
    let disposed = false;
    let owned: Awaited<ReturnType<typeof newClient>> | undefined;
    const frameObservation = observeFirstFrame(video);
    const unregister = registerPlayback(() => {
      disposed = true;
      frameObservation.cancel();
      if (playback) playback.exit('profile_changed');
      else { status = 'Your Jellyfin profile changed. Reopen this title to continue.'; busy = false; }
    });
    video.crossOrigin = 'anonymous';
    void newClient().then(c => {
      if (disposed) { c.free(); return; }
      owned = c;
      playback = new Playback(c, {
        get currentTime() { return scrubbing ? scrubStart : video.currentTime; }, get paused() { return scrubbing ? !wasPlaying : video.paused; },
        get positionReady() { return !installing; },
        get muted() { return video.muted; }, get volume() { return video.volume; }, detach, attach,
      }, updateView, () => {
        records.clear();
        void client().then(c => c.invalidate_reads());
      }, frameObservation.parent);
      const mp4 = !!video.canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"');
      void playback.create(itemId, context, { mp4, h264: mp4, aac: mp4, native_hls: !!video.canPlayType('application/vnd.apple.mpegurl'), mse_hls: Hls.isSupported(), webvtt: 'textTracks' in video }, beginning);
    }).catch(() => {
      frameObservation.cancel();
      if (!disposed) { status = 'Screenroom could not open the player. Return to details to try again.'; busy = false; }
    });
    return () => {
      frameObservation.cancel();
      disposed = true; unregister(); playback?.exit(); detach();
      if (playback) void playback.settled().finally(() => owned?.free());
      else owned?.free();
    };
  });
  function track(kind: 'audio' | 'subtitle', id: string) {
    void playback?.update({ audio_track_id: kind === 'audio' ? id : null, subtitle_track_id: kind === 'subtitle' && id ? id : null, subtitles_off: kind === 'subtitle' && !id });
  }
</script>

<svelte:document onvisibilitychange={() => { if (document.hidden) cancelAutoplay(); }} />
<svelte:window onpagehide={cancelAutoplay} onkeydown={keyDown} onpointerup={() => endScrub(true)} onpointercancel={() => endScrub(false)} onblur={() => endScrub(false)} />
<section bind:this={surface} aria-label={`${title} player`} tabindex="-1"
  onpointermove={reveal} onpointerdown={pointerDown}
  onfocusin={event => { keyboardFocus = tabNavigation && isChromeFocus(event.target); }}
  onfocusout={event => { if (!isChromeFocus(event.relatedTarget)) keyboardFocus = false; }}>
  <header class:hidden={!controlsVisible} inert={!controlsVisible}>
    <button class="icon" data-player-back onclick={() => { dismissMenu(); onClose(); }} aria-label="Back to details" title="Back to details"><PlayerIcon name="back" /></button>
    <h1 title={title}>{title}</h1>
  </header>
  <div class="stage">
  <video bind:this={video} crossorigin="anonymous" preload="metadata" playsinline aria-label={`${title} video`}
    style:object-fit={size === 'fill' ? 'cover' : 'contain'} style:transform={size.startsWith('1.') ? `scale(${size})` : 'none'}
    onloadeddata={syncMedia} ondurationchange={syncMedia} onvolumechange={syncMedia}
    onplay={syncMedia} onemptied={syncMedia}
    onwaiting={() => { buffering = !video.paused; }} oncanplay={() => { buffering = false; syncMedia(); }}
    onplaying={() => { buffering = false; syncMedia(); autoplayBlocked = false; if (!installing) void playback?.event(playback.started ? 'resumed' : 'started'); }}
    onpause={() => { buffering = false; syncMedia(); if (!installing && !scrubbing && video.paused && !video.ended) void playback?.event('paused'); }}
    onseeked={() => {
      syncMedia();
      if (scrubbing) {
        if (pendingPreview) scrub(targetTime);
      } else if (!installing && !video.ended) void playback?.event('seeked');
    }}
    ontimeupdate={() => { syncMedia(); if (!installing && !scrubbing && !video.seeking && session?.transport) playback?.progress(); }}
    onended={finish}
    onerror={() => {
      if (video.getAttribute('src') && video.error && video.error.code !== MediaError.MEDIA_ERR_ABORTED)
        void playback?.mediaError(video.error.code === MediaError.MEDIA_ERR_NETWORK);
    }}>
    Your browser does not support video playback.
  </video>
  {#if size !== 'fit' && captions}<div class="captions">{captions}</div>{/if}
  {#if !scrubbing && (playDisabled || buffering)}
    <div class="state" role="status">
      <div class="state-content">
        {#if unavailable}
          <span class="problem"><PlayerIcon name="close" size={68} /></span>
          <h2>{session ? 'Playback stopped' : 'Unable to start playback'}</h2>
          <p>{status}</p>
          <div class="state-actions">
            {#if playback?.canRetryCreate}<button onclick={() => playback?.retryCreate()}>Retry playback</button>{/if}
            <button onclick={onClose}>Return to details</button>
          </div>
        {:else}
          <span class="sweep" aria-hidden="true"></span>
          <span class="sr-only">{buffering ? 'Buffering' : 'Loading video'}</span>
        {/if}
      </div>
    </div>
  {/if}
  </div>
  <div class="controls" class:hidden={!controlsVisible} inert={!controlsVisible} aria-label="Playback controls">
    {#if autoplayBlocked}<p class="hint" role="status">Press Play to begin.</p>{/if}
    <div class="timeline" role="group" aria-label="Playback time">
      <span class="elapsed"><DotText text={!positioned && !duration && percent ? `${percent}%` : formatTime(logicalTime)} height={1.3125}/></span>
      <span class="slider position">
        <span class="level warm"><span style:width={`${played}%`}></span></span>
        <input bind:this={timeline} aria-label="Playback position" type="range" min={duration ? offset : 0} max={duration || 100} step="0.001" value={duration ? logicalTime : percent} disabled={seekDisabled} aria-valuetext={duration ? `${formatTime(logicalTime)} of ${formatTime(duration)}` : `${percent}%`}
          onpointerdown={event => { beginScrub(); showTime(event); }} onpointermove={showTime} onpointerleave={() => preview = undefined} oninput={event => scrub(Number(event.currentTarget.value))} />
        {#if !disabled && duration && !detailsOpen}
          {@const ratio = scrubbing ? played / 100 : preview ?? played / 100}
          <span aria-hidden="true" class="preview" class:shown={preview !== undefined || scrubbing} style:left={`${ratio * 100}%`}>{formatTime(offset + ratio * (duration - offset))}</span>
        {/if}
      </span>
      <span class="time">{duration ? formatTime(duration) : '–:––'}</span>
    </div>
    <div class="toolbar">
      <div class="transport" class:covered={playDisabled || buffering || detailsOpen || scrubbing}>
        <button class="icon" disabled={disabled} onclick={() => seek(logicalTime - 10)} aria-label="Back 10 seconds" title="Back 10 seconds"><PlayerIcon name="rewind" size={39} /></button>
        <button bind:this={playButton} class="icon play" disabled={playDisabled} onclick={togglePlay} aria-label={paused ? 'Play' : 'Pause'} title={paused ? 'Play' : 'Pause'}><PlayerIcon name={paused ? 'play' : 'pause'} size={42} /></button>
        <button class="icon" disabled={disabled} onclick={() => seek(logicalTime + 10)} aria-label="Forward 10 seconds" title="Forward 10 seconds"><PlayerIcon name="forward" size={39} /></button>
      </div>
      <button bind:this={muteButton} class="icon" disabled={disabled} onclick={toggleMute} aria-label={muted || volume === 0 ? 'Unmute' : 'Mute'} title={muted || volume === 0 ? 'Unmute' : 'Mute'}><PlayerIcon name={muted || volume === 0 ? 'muted' : 'volume'} /></button>
      <span class="slider volume"><span class="level"><span style:width={`${muted ? 0 : volume * 100}%`}></span></span><input bind:this={volumeSlider} data-vertical aria-label="Volume" type="range" min="0" max="1" step="0.05" value={muted ? 0 : volume} disabled={disabled} oninput={event => setVolume(Number(event.currentTarget.value))} /></span>
      <div class="spacer"></div>
      {#if session?.tracks.some(t => t.kind === 'subtitle')}
        <button bind:this={subtitlesButton} class="icon" class:selected={session.tracks.some(t => t.kind === 'subtitle' && t.selected)} aria-label="Subtitle tracks" title="Subtitle tracks" aria-expanded={detailsOpen && subtitlesOnly} aria-controls="player-settings" onclick={() => toggleSettings(true)}><PlayerIcon name="subtitles" /></button>
      {/if}
      <button bind:this={settingsButton} class="icon" aria-label="Playback settings" title="Playback settings" aria-expanded={detailsOpen && !subtitlesOnly} aria-controls="player-settings" onclick={() => toggleSettings()}><PlayerIcon name="settings" /></button>
      <button class="icon" disabled={!fullscreenSupported} aria-label={!fullscreenSupported ? 'Fullscreen unavailable' : fullscreen ? 'Exit fullscreen' : 'Fullscreen'} title={fullscreenSupported ? fullscreen ? 'Exit fullscreen' : 'Fullscreen' : 'Fullscreen unavailable'} onclick={() => { dismissMenu(); onFullscreen?.(); }}><PlayerIcon name={fullscreen ? 'shrink' : 'fullscreen'} /></button>
    </div>
  {#if detailsOpen}
  <div bind:this={settingsPanel} class="settings" id="player-settings" role="region" tabindex="-1" aria-label={subtitlesOnly ? 'Subtitle tracks' : 'Playback settings'}>
  <button class="icon dismiss" aria-label="Close menu" onclick={dismissMenu}><PlayerIcon name="close" size={23}/></button>
  {#if subtitlesOnly}
    <h2>Subtitles</h2>
    <button class="choice" aria-pressed={!session?.tracks.some(t => t.kind === 'subtitle' && t.selected)} disabled={busy || blocked} onclick={() => track('subtitle', '')}>Off</button>
    {#each session?.tracks.filter(t => t.kind === 'subtitle') ?? [] as choice}
      <button class="choice" aria-pressed={choice.selected} disabled={busy || blocked || !choice.available || choice.subtitle_mode === 'unavailable'} onclick={() => track('subtitle', choice.id)}>{choice.display_name}{choice.subtitle_mode === 'burn_in' ? ' (shown in video)' : ''}</button>
    {/each}
  {:else}
  <h2>Playback settings</h2>
  <label>Video size<select bind:value={size}>
    <option value="fit">Fit</option>
    <option value="fill">Fill</option>
    {#each ['1.1', '1.2', '1.3', '1.4', '1.5'] as zoom}
      <option value={zoom}>Zoom {zoom}×</option>
    {/each}
  </select></label>
  <label class="compact-volume">Volume
    <span class="slider"><span class="level"><span style:width={`${muted ? 0 : volume * 100}%`}></span></span><input aria-label="Volume" type="range" min="0" max="1" step="0.05" value={muted ? 0 : volume} disabled={disabled} oninput={event => setVolume(Number(event.currentTarget.value))} /></span>
  </label>
  {#if session?.tracks.some(t => t.kind === 'audio')}
    <label>Audio<select aria-label="Audio" disabled={busy || blocked} value={session.tracks.find(t => t.kind === 'audio' && t.selected)?.id ?? ''} onchange={e => track('audio', e.currentTarget.value)}>
      {#each session.tracks.filter(t => t.kind === 'audio') as choice}<option value={choice.id} disabled={!choice.available}>{choice.display_name}{!choice.available ? ' (unavailable)' : ''}</option>{/each}
    </select></label>
  {/if}
  {#if session?.tracks.some(t => t.kind === 'subtitle')}
    <label>Subtitles<select aria-label="Subtitles" disabled={busy || blocked} value={session.tracks.find(t => t.kind === 'subtitle' && t.selected)?.id ?? ''} onchange={e => track('subtitle', e.currentTarget.value)}>
      <option value="">Off</option>
      {#each session.tracks.filter(t => t.kind === 'subtitle') as choice}<option value={choice.id} disabled={!choice.available || choice.subtitle_mode === 'unavailable'}>{choice.display_name}{!choice.available || choice.subtitle_mode === 'unavailable' ? ' (unavailable)' : choice.subtitle_mode === 'burn_in' ? ' (shown in video)' : ''}</option>{/each}
    </select></label>
  {/if}
  <details><summary>Session information</summary>
    <p role="status">{status}</p>
    {#if session && !busy && !playback?.closed}<button onclick={() => playback?.check()}>Check playback status</button>{/if}
    {#if session && !busy && playback?.canRetryTransport}<button onclick={() => playback?.retryUpdate()}>Retry playback change</button>{/if}
  </details>
  {/if}
  </div>
  {/if}
  </div>
</section>

<style>
  section { --edge: max(5vw, env(safe-area-inset-left), env(safe-area-inset-right)); position: relative; flex: 1; min-height: 0; min-width: 0; background: #000; color: var(--you); overflow: hidden; }
  header { position: absolute; z-index: 3; inset: 0 0 auto; display: flex; align-items: center; gap: 12px; padding: max(3vh, env(safe-area-inset-top)) var(--edge) 32px; background: linear-gradient(#000d, #0009 55%, transparent); }
  h1 { flex: 1; min-width: 0; margin: 0; font-size: clamp(1rem, 1.4vw, 1.375rem); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; letter-spacing: -.015em; }
  header, .controls { transition: opacity .2s ease, visibility .2s; }
  .hidden { opacity: 0; visibility: hidden; pointer-events: none; }
  .stage, video { position: absolute; inset: 0; width: 100%; height: 100%; }
  video { display: block; object-fit: contain; background: #000; }
  .stage { overflow: hidden; }
  .captions { position: absolute; inset: auto var(--edge) max(22%, env(safe-area-inset-bottom)); text-align: center; white-space: pre-line; overflow-wrap: anywhere; color: white; font-size: clamp(16px, 4vmin, 40px); text-shadow: 0 1px 3px black, 0 0 5px black; pointer-events: none; }
  .state { position: absolute; inset: 90px 20px 168px; display: grid; place-items: center; text-align: center; overflow: auto; text-shadow: var(--halo); }
  .problem { color: var(--problem); }
  .sweep { width: 126px; height: 14px; margin: .75rem 0; background: linear-gradient(112deg, #495567 30%, #c8dcff 50%, #495567 70%) 50% 0 / 300% 100%; mask: radial-gradient(circle, #000 2px, transparent 2.5px) 0 0 / 7px 7px; }
  @media (prefers-reduced-motion: no-preference) { .sweep { animation: sweep 1.4s linear infinite; } }
  @keyframes sweep { from { background-position: 100% 0; } to { background-position: 0 0; } }
  .state-content { display: grid; justify-items: center; max-width: 420px; margin: auto; }
  h2 { margin: 12px 0; font-size: 1.25rem; font-weight: 500; }
  p { color: var(--muted, #a0a0a0); font-size: .9375rem; line-height: 1.6; }
  .state-actions { display: flex; justify-content: center; flex-wrap: wrap; gap: 8px; margin-top: 24px; }
  .controls { position: absolute; z-index: 2; bottom: 0; left: 0; right: 0; padding: 64px var(--edge) max(6vh, env(safe-area-inset-bottom)); background: linear-gradient(transparent, #000b 36%, #000e); }
  .timeline { display: flex; gap: 16px; align-items: center; }
  .position { flex: 1; }
  .slider .level { --pitch: 6px; }
  .position .level { --pitch: 7px; inset-inline: 10px; }
  .position input { touch-action: none; padding: 0; }
  .elapsed { width: min(7.875rem, 29vw); }
  .time { width: min(5.25rem, 20vw); text-align: end; }
  header, .controls { text-shadow: 0 1px 4px #000; }
  .position input::-webkit-slider-thumb { width: 19px; height: 19px; border-radius: 50%; background: var(--problem); }
  .position input::-moz-range-thumb { width: 19px; height: 19px; border-radius: 50%; background: var(--problem); }
  .time, .preview { font-size: 1.125rem; font-variant-numeric: tabular-nums; white-space: nowrap; color: var(--soft); }
  .preview { position: absolute; display: none; bottom: calc(100% + 18px); pointer-events: none; transform: translateX(-50%); background: #08080beb; padding: .4rem .625rem; border-radius: .5rem; color: var(--you); }
  .preview::after { content: ''; position: absolute; top: 100%; left: 50%; height: 28px; border-left: 3px dotted var(--you); }
  .preview.shown, input:focus-visible + .preview { display: block; }
  .toolbar { display: flex; align-items: center; gap: 8px; }
  .spacer { flex: 1; }
  .transport { display: flex; align-items: center; gap: 12px; margin-right: 18px; }
  .volume { width: clamp(90px, 9vw, 140px); }
  .compact-volume { display: none; }
  button, select { min-height: 44px; }
  .icon { display: grid; place-items: center; width: 48px; height: 48px; flex: none; padding: 0; background: transparent; border-color: transparent; border-radius: .625rem; }
  .icon:hover:enabled { background: #ffffff1a; }
  .icon { position: relative; color: var(--you); }
  .icon.selected::after, .icon[aria-expanded="true"]::after, .choice[aria-pressed="true"]::before { content: ''; width: 7px; height: 7px; border-radius: 50%; background: var(--problem); }
  .icon::after { position: absolute; bottom: 0; }
  .choice { width: 100%; justify-content: start; background: transparent; border: none; margin-top: .25rem; }
  .choice[aria-pressed="true"] { background: var(--unlit), #202024; color: var(--you); }
  .icon:focus-visible { --dots: radial-gradient(circle, rgb(250 245 235 / .22) 1px, transparent 1.4px) 0 50% / 6px 6px; background: var(--dots), #111114; }
  .settings { position: absolute; right: var(--edge); bottom: calc(100% - 52px); width: 360px; max-width: calc(100% - 48px); max-height: max(44px, calc(90dvh - 202px)); overflow: auto; overscroll-behavior: contain; box-sizing: border-box; padding: 20px; background: rgb(15 15 17 / .94); backdrop-filter: blur(16px); border: 1px solid var(--border); border-radius: 16px; box-shadow: 0 8px 32px #0008; }
  .settings h2 { margin: 0 0 20px; font-size: 1.125rem; font-weight: 600; padding-right: 44px; }
  .dismiss { position: absolute; top: 6px; right: 6px; }
  label { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; margin-bottom: 16px; font-size: 1rem; }
  select { width: 100%; min-width: 0; text-overflow: ellipsis; }
  .settings p { overflow-wrap: anywhere; }
  summary { min-height: 44px; padding: .625rem; margin-inline: -.625rem; border-radius: .625rem; color: var(--muted); font-size: .9375rem; }
  details button { width: 100%; margin-top: 8px; }
  .hint { margin: 0; font-size: .9375rem; }
  @media (max-width: 740px), (max-height: 480px) {
    .transport { position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%); gap: 5vw; margin: 0; }
    .transport.covered { visibility: hidden; }
    .transport .icon { background: #0009; border-radius: 50%; width: 60px; height: 60px; }
    .transport .play { width: 76px; height: 76px; }
    .timeline { gap: 8px; }
    .timeline :global(.dot-text) { max-width: 29vw; }
    .time { font-size: .9375rem; }
    .volume { width: 80px; }
    .settings { max-width: calc(100% - 24px); }
    h2 { font-size: 18px; }
  }
  @media (max-width: 600px) { section { --edge: max(12px, env(safe-area-inset-left), env(safe-area-inset-right)); } .toolbar { gap: 0; } .icon { width: 44px; height: 44px; } }
  @media (max-width: 360px) { .volume { display: none; } .compact-volume { display: grid; } .time { font-size: 14px; } }
  @media (max-height: 480px) { header { padding-top: 4px; padding-bottom: 8px; } .controls { padding-top: 8px; padding-bottom: max(4px, env(safe-area-inset-bottom)); } .settings { bottom: 100%; max-height: calc(100dvh - 168px); padding: 12px; } .state { inset: 56px 16px 104px; } .state-content h2 { margin: 4px; font-size: 16px; } .state-content p { margin: 4px; } .state-actions { margin-top: 8px; } }
  @media (max-height: 360px) { .transport { top: 42%; } .preview { bottom: 100%; } .preview::after { height: 10px; } }
  @media (prefers-reduced-motion: reduce) { header, .controls { transition: none; } }
</style>
