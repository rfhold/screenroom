import type {
  Client, PlaybackSession, PlaybackTransport, PlaybackEventKind, PlaybackTrackChoices,
  CreatePlaybackSessionRequest, UpdatePlaybackSessionRequest, SourceLibraryScope,
  PlaybackClientCapabilities, StopPlaybackSessionRequest,
} from '../../../../../target/client-core/wasm/screenroom_client_core';
import { observeOperation, type Context } from './telemetry';

export function milliseconds(value: string): bigint {
  if (!/^\d{1,20}$/.test(value)) throw new Error('Invalid playback timeline.');
  const ms = BigInt(value);
  if (ms > 922337203685477n) throw new Error('Playback timeline exceeds supported range.');
  return ms;
}
export function seconds(value: string): number {
  const ms = milliseconds(value);
  if (ms > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error('Playback timeline cannot be represented safely.');
  const result = Number(ms) / 1000;
  if (Math.round(result * 1000) !== Number(ms)) throw new Error('Playback timeline cannot be represented safely.');
  return result;
}
export function position(currentTime: number, offset: string): string {
  const ms = Math.round(currentTime * 1000);
  if (!Number.isSafeInteger(ms) || ms < 0) throw new Error('Playback position cannot be represented safely.');
  const result = (BigInt(ms) + milliseconds(offset)).toString();
  milliseconds(result);
  return result;
}
export function mediaURL(value: string, endpoint: string, session: PlaybackSession): string {
  const url = new URL(value);
  const prefix = `/playback/v1/media/${session.session_id}/${session.transport_revision}/`;
  if (url.origin !== new URL(endpoint).origin || url.username || url.password || url.hash
    || !url.pathname.startsWith(prefix)
    || !/^[a-f0-9-]{36}$/.test(url.pathname.slice(prefix.length))
    || [...url.searchParams].length !== 1 || !/^[a-f0-9]{64}$/.test(url.searchParams.get('cap') || '')
    || url.searchParams.get('cap') === session.control_capability) throw new Error('Unsafe gateway media response.');
  return url.href;
}
export interface Media {
  currentTime: number;
  positionReady?: boolean;
  paused: boolean;
  muted: boolean;
  volume: number;
  detach(): void;
  attach(transport: PlaybackTransport, session: PlaybackSession, restore?: { position_ms: string; paused: boolean }): Promise<void>;
}
type PlaybackClient = Pick<Client, 'create_playback_session' | 'get_playback_session' | 'update_playback_session' | 'report_playback_event' | 'stop_playback_session' | 'cancel_all' | 'invalidate_reads'>;
const terminal = (session: PlaybackSession) => ['stopped', 'stopping', 'expired', 'failed', 'uncertain'].includes(session.state);
const unknown = (session: PlaybackSession) => !!session.pending_operation || ['pending', 'uncertain'].includes(session.report_outcome);
function sameTransport(session: PlaybackSession, current: PlaybackSession) {
  return session.session_id === current.session_id && session.control_capability === current.control_capability
    && session.selected_source?.id === current.selected_source?.id
    && session.transport_revision === current.transport_revision && session.transport?.revision === current.transport_revision
    && session.transport.media_url === current.transport?.media_url
    && !session.failure_code && !session.cleanup_pending && !session.pending_operation
    && (session.report_outcome === 'confirmed' || session.report_outcome === 'not_sent');
}
const checkInSettings = 'Open Session information in Playback settings, then choose “Check playback status”.';
function playbackFailure(code: string) {
  switch (code) {
    case 'profile_required': return 'Link your Jellyfin profile in the sidebar before you play this title.';
    case 'profile_changed': return 'Your Jellyfin profile changed. Reopen this title to continue.';
    case 'item_unavailable':
    case 'source_unavailable': return 'This title is not available to play right now.';
    case 'unsupported_media':
    case 'transcoding_unavailable': return 'This video is not available in a format this player supports.';
    case 'playback_authorization_unavailable': return 'Jellyfin could not authorize playback. Check your Jellyfin profile settings.';
    case 'session_expired': return 'Playback expired. Return to details to play the title again.';
    case 'capacity_exhausted': return 'Too many videos are playing. Stop another video or try again later.';
    case 'upstream_unavailable': return 'Screenroom could not reach Jellyfin. Try again later.';
    default: return 'Playback is unavailable right now.';
  }
}

function progressStatus(outcome?: PlaybackSession['report_outcome']) {
  switch (outcome) {
    case 'confirmed': return 'Jellyfin saved your watch progress.';
    case 'pending': return 'Jellyfin has not confirmed your watch progress yet.';
    case 'not_sent': return 'Screenroom tries to sync watch history with Jellyfin in the background.';
    default: return 'Screenroom could not confirm that Jellyfin saved your watch progress.';
  }
}

function exitStatus(reason: string, progress: string) {
  if (reason === 'unsupported_transport') return `This browser cannot play this video format. ${progress}`;
  if (reason === 'media_error') return `Screenroom could not restore the video. Reopen this title to try again. ${progress}`;
  if (reason === 'uncertain_outcome') return `Screenroom could not confirm playback. Playback stopped. ${progress}`;
  if (reason === 'profile_changed') return `${playbackFailure(reason)} ${progress}`;
  return progress;
}

export class Playback {
  session: PlaybackSession | null = null;
  status = '';
  busy = false;
  closed = false;
  started = false;
  blocked = false;
  fallbackUsed = false;
  private reloadUsed = false;
  private updateQueued = false;
  private sequence = 0;
  private chain: Promise<unknown> = Promise.resolve();
  private creation: CreatePlaybackSessionRequest | null = null;
  private pendingUpdate: UpdatePlaybackSessionRequest | null = null;
  private stopBody: StopPlaybackSessionRequest | null = null;
  private heartbeat: ReturnType<typeof setInterval> | undefined;
  private lastProgress = 0;
  private uncertainStart = false;
  private attachedTransport: PlaybackTransport | null = null;
  private lastMediaState: { revision: number; position_ms: string; paused: boolean } | null = null;
  private exitPosition: string | null = null;
  private exitReason: string | null = null;
  constructor(private client: PlaybackClient, private media: Media, private changed: () => void, private personalChanged: () => void = () => {}, private traceContext?: Context) {}
  private notify() { this.changed(); }
  settled() { return this.chain; }
  get canRetryCreate() { return !!this.creation && !this.session && !this.closed && !this.busy; }
  get canRetryTransport() { return !!this.pendingUpdate && !this.closed && !this.blocked && !this.busy; }
  private enqueue(task: () => Promise<void>): Promise<void> {
    const next = this.chain.then(task);
    this.chain = next.catch(() => {});
    return next;
  }
  private snapshotPosition() {
    if (this.exitPosition !== null) return this.exitPosition;
    if (this.attachedTransport && this.media.positionReady !== false) {
      this.lastMediaState = {
        revision: this.attachedTransport.revision,
        position_ms: position(this.media.currentTime, this.attachedTransport.timeline_offset_ms),
        paused: this.media.paused,
      };
    }
    return this.lastMediaState?.position_ms ?? '0';
  }
  private detachMedia() {
    try { this.snapshotPosition(); } catch {}
    this.attachedTransport = null;
    this.media.detach();
  }
  private authority() {
    if (!this.session) throw new Error('No playback session.');
    return { session_id: this.session.session_id, control_capability: this.session.control_capability };
  }
  private async accept(session: PlaybackSession | null, replace: boolean) {
    if (!session) throw new Error('Missing playback session.');
    if (this.session && (session.session_id !== this.session.session_id || session.control_capability !== this.session.control_capability
      || session.transport_revision < this.session.transport_revision)) throw new Error('Stale playback response.');
    if (session.transport && this.session?.transport && session.transport_revision === this.session.transport_revision
      && (session.selected_source?.id !== this.session.selected_source?.id || session.transport.media_url !== this.session.transport.media_url))
      throw new Error('Playback source changed without a new revision.');
    this.session = session;
    this.sequence = Math.max(this.sequence, session.last_accepted_sequence);
    if (this.closed) { await this.stop(this.exitReason ?? 'player_exit'); return; }
    this.blocked = terminal(session) || unknown(session) || !!session.failure_code || session.cleanup_pending;
    this.status = session.failure_code ? playbackFailure(session.failure_code)
      : session.report_outcome === 'not_sent' && !this.started ? 'No watch progress to save yet.' : progressStatus(session.report_outcome);
    if (this.blocked) {
      this.detachMedia();
      if (unknown(session) || session.state === 'uncertain') this.status = 'Screenroom could not confirm your watch progress. Playback did not restart.';
      if (this.heartbeat) clearInterval(this.heartbeat);
      if (unknown(session) || session.state === 'uncertain') { this.closed = true; await this.stop('uncertain_outcome'); }
    } else if (replace && session.transport && this.attachedTransport?.revision !== session.transport.revision) {
      this.detachMedia();
      const restore = {
        position_ms: this.lastMediaState?.revision === session.transport.revision ? this.lastMediaState.position_ms : session.transport.start_position_ms,
        paused: this.lastMediaState?.paused ?? false,
      };
      this.lastMediaState = { revision: session.transport.revision, ...restore };
      this.attachedTransport = session.transport;
      await this.media.attach(session.transport, session, restore);
    } else if (!session.transport) {
      this.detachMedia();
      this.status = `Playback is not ready. ${checkInSettings}`;
    }
    this.notify();
  }
  private async reconcile(replace = false) {
    if (!this.session) return;
    const response = await this.client.get_playback_session(this.authority());
    await this.accept(response.session, replace);
  }
  async check() {
    if (this.closed) return;
    return this.enqueue(async () => {
      if (this.closed) return;
      try { await this.reconcile(true); }
      catch { this.status = 'Playback status could not be confirmed. Playback remains stopped.'; this.detachMedia(); this.blocked = true; this.notify(); }
    });
  }
  async create(item_id: string, scope: SourceLibraryScope, caps: PlaybackClientCapabilities, beginning = false) {
    if (this.creation || this.closed) return;
    this.creation = { request_id: crypto.randomUUID(), item_id, scope: { ...scope }, client_capabilities: { ...caps }, start_policy: beginning ? 'beginning' : 'resume', position_ms: null };
    return this.retryCreate();
  }
  async retryCreate() {
    if (!this.creation || this.session || this.closed) return;
    return this.enqueue(async () => {
      if (this.session || this.closed) return;
      this.busy = true; this.status = ''; this.notify();
      try {
        const response = await observeOperation('playback.create', traceParent => this.client.create_playback_session(this.creation!, traceParent), this.traceContext);
        await this.accept(response.session, true);
        if (!this.closed && !this.blocked && response.session?.transport) this.heartbeat = setInterval(() => { void this.event('heartbeat'); }, 15_000);
      } catch (error) {
        const code = (error as { playback_code?: string; code?: string }).playback_code;
        this.status = code ? playbackFailure(code) : 'Playback was not confirmed. Retry continues the same attempt.';
      } finally { this.busy = false; this.notify(); }
    });
  }
  event(kind: PlaybackEventKind) {
    if (this.closed || this.blocked || !this.session?.transport || (this.busy && kind !== 'started')) return Promise.resolve();
    if (kind === 'started') {
      if (this.started) return Promise.resolve();
    } else if (!this.started) return Promise.resolve();
    const revision = this.session.transport_revision;
    const position_ms = this.snapshotPosition();
    const paused = this.media.paused, muted = this.media.muted, volume = this.media.volume;
    return this.enqueue(async () => {
      if (this.closed || this.blocked || revision !== this.session?.transport_revision) return;
      if (this.sequence >= 0xffffffff) { this.exit('sequence_exhausted'); return; }
      if (kind === 'started') {
        if (this.started) return;
        this.started = true;
      }
      const request = { ...this.authority(), transport_revision: revision, sequence: ++this.sequence, kind, position_ms, paused, muted, volume };
      try {
        // The shared client already reconciles lost replies within the report deadline.
        const response = await this.client.report_playback_event(request);
        if (this.closed) return;
        const receipt = response.session;
        if (!receipt || response.accepted_sequence !== request.sequence || response.report_outcome !== receipt.report_outcome
          || !sameTransport(receipt, this.session) || receipt.last_accepted_sequence !== request.sequence
          || receipt.state !== (paused ? 'paused' : 'playing')) throw new Error('Unconfirmed playback event.');
        await this.accept(receipt, false);
        if (receipt.report_outcome === 'confirmed') { this.client.invalidate_reads(); this.personalChanged(); }
      } catch {
        if (this.closed) return;
        if (kind === 'started') this.uncertainStart = true;
        this.closed = true; this.blocked = true; this.detachMedia();
        if (this.heartbeat) clearInterval(this.heartbeat);
        this.status = 'Screenroom could not confirm playback. Playback stopped.';
        this.notify();
        await this.stop('uncertain_outcome');
      }
      this.notify();
    });
  }
  progress(now = Date.now()) {
    if (now - this.lastProgress < 10_000) return;
    this.lastProgress = now;
    void this.event('progress');
  }
  mediaError(transient: boolean) {
    if (this.closed || this.blocked || this.busy || this.updateQueued || !this.attachedTransport) return Promise.resolve();
    if (!transient || this.reloadUsed) {
      if (!this.fallbackUsed) return this.update(null, true);
      this.exit('media_error');
      return this.settled();
    }
    this.reloadUsed = true;
    this.busy = true;
    this.detachMedia();
    this.notify();
    return this.enqueue(async () => {
      try {
        if (this.closed || !this.session) return;
        const { session } = await this.client.get_playback_session(this.authority());
        if (this.closed) return;
        if (!session || !sameTransport(session, this.session) || session.last_accepted_sequence !== this.sequence
          || session.state !== this.session.state) throw new Error('Media authorization changed.');
        await this.accept(session, true);
      } catch {
        if (!this.closed) this.exit('media_error');
      } finally { this.busy = false; this.notify(); }
    });
  }
  update(track_choices: PlaybackTrackChoices | null, fallback = false) {
    if (this.closed || this.blocked || !this.session?.transport || this.busy || this.updateQueued || (fallback && this.fallbackUsed)) return Promise.resolve();
    const revision = this.session.transport_revision;
    this.updateQueued = true;
    return this.enqueue(async () => {
      this.updateQueued = false;
      if (this.closed || this.blocked || this.busy || revision !== this.session?.transport_revision) return;
      const position_ms = this.snapshotPosition();
      if (fallback) this.fallbackUsed = true;
      this.busy = true;
      this.detachMedia();
      this.notify();
      try {
        this.pendingUpdate = { ...this.authority(), request_id: crypto.randomUUID(), expected_transport_revision: revision, position_ms, track_choices, compatible_transcode_fallback: fallback ? true : null };
        const response = await this.client.update_playback_session(this.pendingUpdate);
        await this.accept(response.session, true);
        this.pendingUpdate = null;
      } catch {
        if (this.closed) return;
        this.blocked = true;
        try {
          const response = await this.client.get_playback_session(this.authority());
          await this.accept(response.session, true);
        } catch { this.detachMedia(); this.status = `Screenroom could not check playback status. ${checkInSettings}`; }
      } finally { this.busy = false; this.notify(); }
    });
  }
  async retryUpdate() {
    if (!this.pendingUpdate || this.closed || this.busy || this.blocked) return;
    const body = this.pendingUpdate;
    this.busy = true; this.detachMedia();
    return this.enqueue(async () => {
      try {
        if (this.closed || this.blocked) return;
        await this.accept((await this.client.update_playback_session(body)).session, true);
        this.pendingUpdate = null;
      }
      catch { this.blocked = true; this.status = `Screenroom could not confirm the playback change. ${checkInSettings}`; }
      finally { this.busy = false; this.notify(); }
    });
  }
  private async stop(reason: string) {
    if (!this.session || this.stopBody) return;
    this.stopBody = { ...this.authority(), request_id: crypto.randomUUID(), final_sequence: Math.min(0xffffffff, ++this.sequence), transport_revision: this.session.transport_revision, position_ms: this.exitPosition ?? this.snapshotPosition(), stop_reason: reason };
    try {
      const response = await this.client.stop_playback_session(this.stopBody);
      const stopped = response.session;
      const outcome = stopped?.state === 'stopped' && !stopped.failure_code && !stopped.pending_operation
        && stopped.session_id === this.stopBody.session_id && stopped.control_capability === this.stopBody.control_capability
        && stopped.transport_revision === this.stopBody.transport_revision && stopped.last_accepted_sequence === this.stopBody.final_sequence
        ? stopped.report_outcome : undefined;
      this.status = exitStatus(reason, progressStatus(outcome));
      if (this.uncertainStart) this.status += ' Screenroom did not repeat the original start attempt.';
      if (outcome === 'confirmed' && reason !== 'profile_changed') { this.client.invalidate_reads(); this.personalChanged(); }
    } catch {
      // Read-only reconciliation, never replay a final personal write automatically.
      if (reason !== 'profile_changed') try { await this.client.get_playback_session(this.authority()); } catch {}
      this.status = exitStatus(reason, progressStatus());
    }
    this.notify();
  }
  exit(reason = 'player_exit', endTime?: number) {
    if (this.closed) return;
    try { this.snapshotPosition(); } catch {}
    this.exitPosition = this.lastMediaState?.position_ms ?? '0';
    if (reason === 'ended' && endTime) this.exitPosition = position(endTime, '0');
    this.exitReason = reason;
    this.closed = true; this.blocked = true;
    this.status = exitStatus(reason, progressStatus('not_sent'));
    if (this.heartbeat) clearInterval(this.heartbeat);
    this.detachMedia();
    if (reason !== 'ended') this.client.cancel_all();
    void this.enqueue(async () => {
      // A cancelled Update may already have rotated the transport. Closed sessions never reattach.
      if (!this.stopBody && this.pendingUpdate && this.pendingUpdate.expected_transport_revision === this.session?.transport_revision) {
        try { await this.reconcile(); } catch { /* Stop with the last verified revision. */ }
      }
      if (!this.stopBody) await this.stop(reason);
    });
    this.notify();
  }
}
