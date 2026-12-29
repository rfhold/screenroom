package org.screenroom.ui

import android.content.Context
import androidx.compose.runtime.*
import androidx.media3.common.C
import androidx.media3.common.AudioAttributes
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionParameters
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel
import org.screenroom.core.*
import java.util.UUID

internal enum class StopOutcome {
    NONE, LOCAL_ONLY, PENDING, UNCERTAIN, CONFIRMED, HISTORY_UNCONFIRMED, SERVER_CLEANUP, RECOVERY_EXPIRED;

    val released get() = this == CONFIRMED || this == HISTORY_UNCONFIRMED || this == SERVER_CLEANUP
}

/** Owns its Client until final cleanup, independently of the catalog composition. */
@UnstableApi
internal class NativePlayback(val player: Player, private val gateway: PlaybackGateway, itemId: String, scope: SourceLibraryScope,
    dispatcher: CoroutineDispatcher = Dispatchers.Main.immediate,
    val startPolicy: PlaybackStartPolicy = PlaybackStartPolicy.RESUME,
    private val mediaItem: (PlaybackSession) -> MediaItem = ::gatewayMediaItem) {
    constructor(context: Context, client: Client, itemId: String, scope: SourceLibraryScope, startPolicy: PlaybackStartPolicy) :
        this(ExoPlayer.Builder(context.applicationContext).setAudioAttributes(AudioAttributes.DEFAULT, true)
            .setHandleAudioBecomingNoisy(true).build(), CorePlaybackGateway(client), itemId, scope, startPolicy = startPolicy)
    private val work = CoroutineScope(SupervisorJob() + dispatcher)
    private val commands = Channel<suspend () -> Unit>(32)
    private val lifetime = PlaybackLifetime()
    private var generation = 0
    private var offset = 0L
    private var detachedPosition: Long? = null
    private var listener: Player.Listener? = null
    private var sequence = 0u
    private var queuedReports = 0
    private var latestReport: ReportPlaybackEventRequest? = null
    private var started = false
    private val startupTime = System.nanoTime()
    private var renderedFirstFrame = false
    private var applying = false
    private var fallbackUsed = false
    private var retriedMedia = false
    private var installed = false
    private var resumeAfterRecovery by mutableStateOf(false)
    private var recovering by mutableStateOf(false)
    private var reportBlocked = false
    private var personalUncertain = false
    private var createPending = true
    private var updateRequest: UpdatePlaybackSessionRequest? = null
    private var stopReason: String? = null
    private var stopRequest: StopPlaybackSessionRequest? = null
    private var closed = false
    var stopOutcome by mutableStateOf(StopOutcome.NONE)
        private set
    val cleanupOpen get() = !active && !closed
    val canRecoverStop get() = cleanupOpen && !busy && (stopRequest != null || stopReason != null)
    private val creation = CreatePlaybackSessionRequest(
        UUID.randomUUID().toString(), itemId, scope,
        PlaybackClientCapabilities(true, true, true, true, false, true),
        startPolicy, null)
    var session by mutableStateOf<PlaybackSession?>(null)
        private set
    var message by mutableStateOf("")
        private set
    var historyUnconfirmed by mutableStateOf(false)
        private set
    var busy by mutableStateOf(true)
        private set
    var buffering by mutableStateOf(false)
        private set
    var failedMedia by mutableStateOf(false)
        private set
    var position by mutableLongStateOf(0)
        private set
    var completed by mutableStateOf(false)
        private set
    var preview by mutableStateOf<Long?>(null)
        private set
    private var previewJob: Job? = null
    private var origin = 0L
    private var resumeAfterPreview = false
    val duration get() = session?.transport?.durationMs?.let(::playbackMilliseconds)?.takeIf { it > 0 }
    var playing by mutableStateOf(false)
        private set
    var paused by mutableStateOf(true)
        private set
    var volume by mutableFloatStateOf(1f)
        private set
    val active get() = lifetime.active
    val canControl get() = active && !busy && !reportBlocked && updateRequest == null && session?.transport != null && !failedMedia
    val canToggle get() = canControl || (recovering && active && !busy)
    val pauseRequested get() = if (recovering) !resumeAfterRecovery else paused
    val canRetryCreate get() = createPending && !busy && active
    val canRetryTransport get() = updateRequest != null && !personalUncertain && !busy && active
    val canFallback get() = active && failedMedia && !recovering && !fallbackUsed && !reportBlocked && !busy && updateRequest == null && session?.transport != null

    private inner class PlaybackListener(private val revisionGeneration: Int) : Player.Listener {
        private val current get() = active && generation == revisionGeneration
        override fun onRenderedFirstFrame() {
            if (!current || renderedFirstFrame || session?.transport == null) return
            renderedFirstFrame = true
            recordAppFirstFrame(System.nanoTime() - startupTime)
        }
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            if (!current) return
            playing = isPlaying
            paused = !player.playWhenReady
            if (applying || busy || reportBlocked || failedMedia) return
            if (isPlaying && !started) {
                started = true
                event(PlaybackEventKind.STARTED)
            }
        }
        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            if (!current) return
            paused = !playWhenReady
            if (preview == null && !applying && !busy && !reportBlocked && !failedMedia && started && player.playbackState != Player.STATE_ENDED)
                event(if (playWhenReady) PlaybackEventKind.RESUMED else PlaybackEventKind.PAUSED)
        }
        override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
            if (current && preview == null && reason == Player.DISCONTINUITY_REASON_SEEK && !applying && canControl && started) event(PlaybackEventKind.SEEKED)
        }
        override fun onPlaybackStateChanged(playbackState: Int) {
            if (!current || failedMedia) return
            buffering = playbackState == Player.STATE_BUFFERING
            if (playbackState == Player.STATE_ENDED && preview == null) stop("ended")
        }
        override fun onPlayerError(error: PlaybackException) {
            if (!current || failedMedia) return
            resumeAfterRecovery = if (preview != null) resumeAfterPreview else player.playWhenReady
            val target = currentPosition()
            detachedPosition = target
            failedMedia = true
            discardPreview()
            player.pause()
            if (!retriedMedia && !busy && !reportBlocked && updateRequest == null && session?.transport != null &&
                error.errorCode in setOf(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
                    PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT)) {
                retriedMedia = true
                recovering = true
                buffering = true
                work.launch {
                    delay(1000)
                    if (!current || !recovering) return@launch
                    recovering = false
                    buffering = false
                    if (busy || reportBlocked || updateRequest != null) {
                        mediaFailure()
                        return@launch
                    }
                    applying = true
                    try {
                        player.seekTo(mediaPosition(target, offset))
                        detachedPosition = null
                        failedMedia = false
                        message = ""
                        player.playWhenReady = resumeAfterRecovery
                        player.prepare()
                    } catch (_: IllegalStateException) {
                        detachedPosition = target
                        failedMedia = true
                        player.pause()
                        mediaFailure()
                    } finally { applying = false }
                }
            } else mediaFailure()
        }
    }

    private fun mediaFailure() {
        buffering = false
        message = if (canFallback) "Could not play this video. Try compatible playback in Settings."
            else "Could not play this video. Check playback status in Settings."
    }

    init {
        attachListener()
        work.launch {
            for (command in commands) command()
        }
        enqueue { create() }
        work.launch {
            var ticks = 0
            while (active) {
                delay(1000)
                if (!active) break
                position = currentPosition()
                ticks++
                if (ticks % 15 == 0 && canControl && started)
                    event(if (ticks % 30 == 0 && playing && preview == null) PlaybackEventKind.PROGRESS else PlaybackEventKind.HEARTBEAT)
            }
        }
    }

    private fun enqueue(action: suspend () -> Unit) {
        if (commands.trySend(action).isSuccess) return
        if (active) {
            busy = false
            block("Playback controls stopped responding. Stop playback before you try again.", personal = true)
        } else work.launch { commands.send(action) }
    }
    private fun attachListener() {
        listener?.let(player::removeListener)
        listener = PlaybackListener(generation).also(player::addListener)
    }
    private fun currentPosition() = lifetime.finalPosition ?: detachedPosition ?: if (preview != null) origin else logicalPosition(player.currentPosition, offset)
    private fun healthy(value: PlaybackSession) = value.state in setOf(PlaybackState.READY, PlaybackState.PLAYING, PlaybackState.PAUSED) &&
        value.transport?.revision == value.transportRevision && value.pendingOperation == null && !value.cleanupPending &&
        value.failureCode == null && value.reportOutcome in setOf(PlaybackReportOutcome.CONFIRMED, PlaybackReportOutcome.NOT_SENT)

    private fun PlaybackSession.sameOwner(other: PlaybackSession) =
        sessionId == other.sessionId && controlCapability == other.controlCapability

    private fun PlaybackSession.sameTransport(other: PlaybackSession) = sameOwner(other) &&
        transportRevision == other.transportRevision && selectedSource?.id == other.selectedSource?.id &&
        transport?.mediaUrl == other.transport?.mediaUrl

    private suspend fun create() {
        if (!active || !createPending) return
        busy = true
        try {
            val result = gateway.create(creation)
            session = result
            createPending = false
            sequence = result.lastAcceptedSequence
            if (active) applySession(result, true)
        } catch (error: Exception) {
            currentCoroutineContext().ensureActive()
            if (active) message = playbackFailure(error)
        }
        finally { busy = false }
    }

    private fun applySession(value: PlaybackSession, play: Boolean) {
        if (!active) return
        session = value
        if (!healthy(value) || value.transport == null) {
            block("Playback is unavailable or your watch progress could not be confirmed. Stop playback before you try again.")
            return
        }
        val transport = value.transport!!
        if (personalUncertain) {
            block("Could not confirm your watch progress. Stop playback before you try again.")
            return
        }
        reportBlocked = false
        recovering = false
        generation++
        applying = true
        try {
            attachListener()
            offset = playbackMilliseconds(transport.timelineOffsetMs)
            position = playbackMilliseconds(transport.startPositionMs)
            detachedPosition = null
            val sidecarSelected = value.tracks.any { it.selected && it.available && it.subtitleMode == PlaybackSubtitleMode.WEBVTT && it.mediaUrl != null }
            player.trackSelectionParameters = TrackSelectionParameters.Builder().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, !sidecarSelected).build()
            player.setMediaItem(mediaItem(value), mediaPosition(position, offset))
            installed = true
            failedMedia = false
            message = ""
            player.playWhenReady = play
            player.prepare()
        } finally { applying = false }
    }

    private fun block(text: String, personal: Boolean = false) {
        if (personal) personalUncertain = true
        reportBlocked = true
        recovering = false
        applying = true
        detachedPosition = currentPosition()
        discardPreview()
        position = detachedPosition!!
        generation++
        listener?.let(player::removeListener)
        listener = null
        player.stop()
        player.clearMediaItems()
        playing = false
        paused = true
        buffering = false
        applying = false
        message = text
    }

    private fun event(kind: PlaybackEventKind) {
        val value = session ?: return
        if (!active || reportBlocked || busy || !started) return
        if (sequence == UInt.MAX_VALUE) { block("This playback session reached its limit. Stop playback before you try again."); return }
        sequence++
        val event = ReportPlaybackEventRequest(value.sessionId, value.controlCapability, value.transportRevision,
            sequence, kind, currentPosition().toString(), !player.playWhenReady, player.volume == 0f, player.volume.toDouble())
        // Reserve command capacity for transport changes and Stop. Only unsent events can coalesce.
        if (latestReport != null) {
            if (kind != PlaybackEventKind.HEARTBEAT) latestReport = event
            return
        }
        val coalesce = queuedReports >= 8
        if (coalesce) latestReport = event
        queuedReports++
        val revisionGeneration = generation
        enqueue {
            queuedReports--
            val body = if (coalesce) requireNotNull(latestReport).also { latestReport = null } else event
            if (!active || reportBlocked || generation != revisionGeneration) return@enqueue
            try {
                val response = gateway.report(body)
                val result = response.session
                if (active && generation == revisionGeneration) {
                    if (result == null || !healthy(result) || !result.sameTransport(value) ||
                        result.state != (if (body.paused) PlaybackState.PAUSED else PlaybackState.PLAYING) ||
                        response.acceptedSequence != body.sequence || result.lastAcceptedSequence != body.sequence ||
                        response.reportOutcome != result.reportOutcome) {
                        block("Could not confirm your watch progress. Check playback status or stop playback in Settings.", personal = true)
                    } else {
                        session = result
                        if (body.kind != PlaybackEventKind.HEARTBEAT && result.reportOutcome == PlaybackReportOutcome.NOT_SENT)
                            historyUnconfirmed = true
                    }
                }
            } catch (_: Exception) {
                currentCoroutineContext().ensureActive()
                if (active && generation == revisionGeneration)
                    block("Could not confirm your watch progress. Check playback status or stop playback in Settings.", personal = true)
            }
        }
    }

    fun retryCreate() { if (canRetryCreate) { busy = true; enqueue { create() } } }
    fun togglePlay() {
        if (recovering) changePlaying(!resumeAfterRecovery)
        else if (preview != null) finishPreview(true)
        else if (canControl) changePlaying(!player.playWhenReady)
    }
    fun changePlaying(value: Boolean) {
        if (recovering && active) {
            resumeAfterRecovery = value
            return
        }
        if (!canControl) return
        if (preview != null) finishPreview(true, value)
        else if (value) player.play() else player.pause()
    }
    fun changeVolume(value: Float) { if (canControl) { volume = value.coerceIn(0f, 1f); player.volume = volume } }
    fun seekBy(delta: Long) {
        if (!canControl) return
        if (preview != null) { previewAt(preview!! + delta); return }
        seekTo(currentPosition() + delta)
    }
    fun seekTo(logical: Long) {
        if (!canControl) return
        val target = logical.coerceIn(0, duration ?: MAX_PLAYBACK_MS)
        if (target == duration) { stop("ended"); return }
        position = target
        if (target < offset) update(null, false, target) else player.seekTo(mediaPosition(target, offset))
    }
    fun previewAt(logical: Long) {
        if (!canControl) return
        val end = duration ?: return
        if (preview == null) {
            origin = currentPosition()
            resumeAfterPreview = player.playWhenReady
            preview = origin
            player.pause()
            (player as? ExoPlayer)?.setScrubbingModeEnabled(true)
        }
        preview = logical.coerceIn(0, end)
        if (previewJob?.isActive == true) return
        previewJob = work.launch {
            delay(65)
            val target = preview ?: return@launch
            if (canControl && target >= offset && target < end) player.seekTo(mediaPosition(target, offset))
        }
    }
    private fun discardPreview() {
        if (preview == null) return
        previewJob?.cancel()
        (player as? ExoPlayer)?.setScrubbingModeEnabled(false)
        preview = null
    }
    fun finishPreview(commit: Boolean, resume: Boolean = resumeAfterPreview): Boolean {
        val target = preview ?: return false
        if (!canControl) return false
        if (commit && target == duration) { stop("ended"); return true }
        val destination = if (commit) target else origin
        val preOffset = destination < offset
        if (!preOffset) player.seekTo(mediaPosition(destination, offset))
        position = destination
        discardPreview()
        if (preOffset) update(null, false, destination, resume)
        else {
            applying = true
            try { if (resume) player.play() } finally { applying = false }
            if (commit && destination != origin) event(PlaybackEventKind.SEEKED)
            else if (resume != resumeAfterPreview) event(if (resume) PlaybackEventKind.RESUMED else PlaybackEventKind.PAUSED)
        }
        return true
    }
    fun choose(track: PlaybackTrack?) {
        val choices = when (track?.kind) {
            PlaybackTrackKind.AUDIO -> PlaybackTrackChoices(track.id, null, false)
            else -> PlaybackTrackChoices(null, track?.id, track == null)
        }
        update(choices, false, currentPosition())
    }
    fun fallback() { if (canFallback) { fallbackUsed = true; update(null, true, currentPosition()) } }
    private fun update(choices: PlaybackTrackChoices?, fallback: Boolean, target: Long, resume: Boolean = player.playWhenReady) {
        val value = session ?: return
        if (!active || busy || recovering || reportBlocked || updateRequest != null) return
        updateRequest = UpdatePlaybackSessionRequest(value.sessionId, value.controlCapability, UUID.randomUUID().toString(),
            value.transportRevision, target.toString(), choices, fallback.takeIf { it })
        busy = true
        applying = true; player.pause(); applying = false
        enqueue { sendUpdate(resume) }
    }
    private suspend fun sendUpdate(resume: Boolean) {
        val request = updateRequest ?: return
        if (!active || personalUncertain) { busy = false; return }
        busy = true
        try {
            val result = gateway.update(request)
            if (result.sessionId != request.sessionId || result.controlCapability != request.controlCapability ||
                result.transportRevision <= request.expectedTransportRevision) {
                if (active) block("Could not verify the playback change. Stop playback before you try again.", personal = true)
                return
            }
            session = result
            updateRequest = null
            if (active) {
                applySession(result, resume)
            }
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            if (active) message = "Could not confirm the playback change. Retry it or check playback status in Settings."
        }
        finally { busy = false }
    }
    fun retryTransport() { if (canRetryTransport) { busy = true; enqueue { sendUpdate(false) } } }
    fun checkSession() {
        if (!active) { checkStop(); return }
        val value = session ?: return
        if (!active || busy) return
        busy = true
        enqueue {
            try {
                val result = gateway.get(GetPlaybackSessionRequest(value.sessionId, value.controlCapability))
                if (active) {
                    val unchanged = value.transportRevision == result.transportRevision
                    if (reportBlocked || !healthy(result) || !result.sameOwner(value) || result.transportRevision < value.transportRevision ||
                        unchanged && !result.sameTransport(value)) {
                        block("Could not verify playback status. Stop playback before you try again.")
                    } else if (!unchanged) {
                        updateRequest = null
                        applySession(result, false)
                    } else {
                        session = result
                        message = if (updateRequest != null) "The playback change is still unconfirmed. Retry the change or stop playback." else "Playback status checked."
                    }
                }
            } catch (_: Exception) {
                currentCoroutineContext().ensureActive()
                if (active) message = "Could not check playback status. No changes were made."
            }
            finally { busy = false }
        }
    }

    fun stop(reason: String) {
        if (!active) return
        completed = reason == "ended"
        if (installed) position = lifetime.stop(if (completed) duration ?: currentPosition() else currentPosition())
        else lifetime.stopBeforeInstall()
        discardPreview()
        generation++
        recovering = false
        playing = false
        paused = true
        buffering = false
        listener?.let(player::removeListener)
        listener = null
        player.stop()
        player.clearMediaItems()
        player.release()
        busy = true
        stopOutcome = StopOutcome.LOCAL_ONLY
        message = "Playback stopped on this device. Waiting for the server…"
        work.launch {
            delay(60_000)
            if (!closed) {
                stopOutcome = StopOutcome.RECOVERY_EXPIRED
                message = "Playback stopped on this device. The server did not confirm the stop before time ran out."
                closeGateway()
            }
        }
        enqueue {
            val value = session
            val finalPosition = lifetime.finalPosition ?: value?.transport?.startPositionMs?.let {
                runCatching { playbackMilliseconds(it) }.getOrNull()
            }
            if (value != null && finalPosition != null) {
                position = lifetime.stop(finalPosition)
                stopReason = reason
                sendStop()
            } else {
                message = "Playback stopped on this device. Could not confirm whether the session closed on the server."
                closeGateway()
            }
        }
    }

    private suspend fun sessionForStop(): PlaybackSession? {
        val previous = session ?: return null
        if (updateRequest == null) return previous
        return try {
            val current = gateway.get(GetPlaybackSessionRequest(previous.sessionId, previous.controlCapability))
            currentCoroutineContext().ensureActive()
            require(current.sameOwner(previous) && current.selectedSource?.id == previous.selectedSource?.id &&
                healthy(current) && current.lastAcceptedSequence in previous.lastAcceptedSequence..sequence &&
                (current.sameTransport(previous) || previous.transportRevision < UInt.MAX_VALUE &&
                    current.transportRevision == previous.transportRevision + 1u))
            current
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            stopOutcome = StopOutcome.UNCERTAIN
            message = "Playback stopped on this device. Could not verify the playback change. Retry stop or check its status."
            null
        }
    }

    private suspend fun prepareStop(): StopPlaybackSessionRequest? {
        stopRequest?.let { return it }
        val reason = stopReason ?: return null
        val finalPosition = lifetime.finalPosition ?: return null
        val value = sessionForStop() ?: return null
        val finalSequence = if (sequence < UInt.MAX_VALUE) sequence + 1u else sequence
        return StopPlaybackSessionRequest(value.sessionId, value.controlCapability, UUID.randomUUID().toString(),
            finalSequence, value.transportRevision, finalPosition.toString(), reason).also { stopRequest = it }
    }

    private suspend fun sendStop() {
        busy = true
        stopOutcome = StopOutcome.PENDING
        message = "Playback stopped on this device. Waiting for the server…"
        try {
            val request = prepareStop() ?: return
            acceptStop(gateway.stop(request).session)
        }
        catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            stopOutcome = StopOutcome.UNCERTAIN
            message = "Playback stopped on this device. The server did not confirm the stop. Retry the stop or check its status."
        } finally { busy = false }
    }

    private fun acceptStop(value: PlaybackSession?) {
        if (closed) return
        val request = stopRequest ?: return
        stopOutcome = when {
            value == null || value.sessionId != request.sessionId || value.controlCapability != request.controlCapability ||
                value.transportRevision != request.transportRevision || value.failureCode != null -> StopOutcome.UNCERTAIN
            value.state == PlaybackState.STOPPED && value.reportOutcome == PlaybackReportOutcome.NOT_SENT &&
                value.pendingOperation == null && value.lastAcceptedSequence == request.finalSequence ->
                if (value.cleanupPending) StopOutcome.SERVER_CLEANUP else StopOutcome.HISTORY_UNCONFIRMED
            value.cleanupPending || value.pendingOperation != null || value.reportOutcome == PlaybackReportOutcome.PENDING ||
                value.state == PlaybackState.STOPPING -> StopOutcome.PENDING
            value.state == PlaybackState.STOPPED && value.reportOutcome == PlaybackReportOutcome.CONFIRMED -> StopOutcome.CONFIRMED
            else -> StopOutcome.UNCERTAIN
        }
        message = when (stopOutcome) {
            StopOutcome.CONFIRMED -> "Playback stopped."
            StopOutcome.HISTORY_UNCONFIRMED, StopOutcome.SERVER_CLEANUP -> "Playback stopped. Watch history sync runs in the background."
            StopOutcome.PENDING -> "Playback stopped on this device. The server has not finished closing the session or saving your progress."
            else -> "Playback stopped on this device. The server could not confirm the stop or your watch progress."
        }
        if (stopOutcome.released) closeGateway()
    }

    fun retryStop() {
        if (!canRecoverStop) return
        busy = true
        enqueue { sendStop() }
    }

    private fun checkStop() {
        if (!canRecoverStop) return
        busy = true
        enqueue {
            try {
                val request = stopRequest
                if (request != null) acceptStop(gateway.get(GetPlaybackSessionRequest(request.sessionId, request.controlCapability)))
                else if (sessionForStop() != null) message = "Playback stopped on this device. Retry stop to close the server session."
            }
            catch (_: Exception) {
                currentCoroutineContext().ensureActive()
                stopOutcome = StopOutcome.UNCERTAIN
                message = "Playback stopped on this device. Could not check whether the server confirmed the stop."
            } finally { busy = false }
        }
    }

    private fun closeGateway() {
        if (closed) return
        closed = true
        busy = false
        session = null
        stopReason = null
        stopRequest = null
        updateRequest = null
        gateway.close()
        commands.close()
        work.cancel()
    }
}

@UnstableApi
internal fun gatewayMediaItem(value: PlaybackSession): MediaItem {
    val transport = requireNotNull(value.transport)
    val subtitles = value.tracks.filter { it.selected && it.available && it.subtitleMode == PlaybackSubtitleMode.WEBVTT && it.mediaUrl != null }
        .map { MediaItem.SubtitleConfiguration.Builder(android.net.Uri.parse(it.mediaUrl!!))
            .setMimeType(MimeTypes.TEXT_VTT).setLabel(it.displayName).setLanguage(it.language)
            .setSelectionFlags(C.SELECTION_FLAG_DEFAULT).build() }
    val mimeType = if (transport.mimeType.equals("application/vnd.apple.mpegurl", ignoreCase = true)) MimeTypes.APPLICATION_M3U8 else transport.mimeType
    return MediaItem.Builder().setUri(transport.mediaUrl).setMimeType(mimeType).setSubtitleConfigurations(subtitles).build()
}
