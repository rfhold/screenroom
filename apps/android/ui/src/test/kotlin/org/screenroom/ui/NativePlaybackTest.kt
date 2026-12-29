@file:OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package org.screenroom.ui

import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.test.*
import org.junit.Assert.*
import org.junit.Test
import org.screenroom.core.*
import java.lang.reflect.Proxy

class NativePlaybackTest {
    private class MediaError(code: Int) : PlaybackException("private", null, code, android.os.Bundle(), 0L)

    private class Media {
        lateinit var listener: Player.Listener
        var position = 0L
        var playing = false
        var wanted = false
        var volume = 1f
        var releases = 0
        var installs = 0
        var prepares = 0
        val seeks = mutableListOf<Long>()
        val player = Proxy.newProxyInstance(Player::class.java.classLoader, arrayOf(Player::class.java)) { _, method, args ->
            when (method.name) {
                "addListener" -> { listener = args!![0] as Player.Listener; null }
                "getCurrentPosition" -> position
                "isPlaying" -> playing
                "getPlayWhenReady" -> wanted
                "getPlaybackState" -> Player.STATE_READY
                "getVolume" -> volume
                "setVolume" -> { volume = args!![0] as Float; null }
                "setMediaItem" -> { installs++; position = args!![1] as Long; null }
                "setPlayWhenReady" -> { wanted = args!![0] as Boolean; null }
                "play" -> { start(); listener.onPlayWhenReadyChanged(true, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST); null }
                "pause" -> { playing = false; wanted = false; listener.onIsPlayingChanged(false); listener.onPlayWhenReadyChanged(false, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST); null }
                "seekTo" -> { position = args!![0] as Long; seeks += position; null }
                "stop" -> { position = 0; playing = false; null }
                "release" -> { releases++; null }
                "prepare" -> { prepares++; null }
                "clearMediaItems", "setTrackSelectionParameters", "removeListener" -> null
                else -> error("Unexpected player call ${method.name}")
            }
        } as Player
        fun start() { playing = true; wanted = true; listener.onIsPlayingChanged(true) }
    }

    private class Gateway : PlaybackGateway {
        var value = PlaybackSession("session", "memory-only", PlaybackState.READY, null, emptyList(),
            PlaybackTransport(PlaybackMethod.DIRECT_PLAY, "video/mp4", "https://example.invalid/gateway", 1u, "500000", "120000", "100000"),
            1u, 0u, PlaybackReportOutcome.CONFIRMED, "", "", null, false, null)
        val creates = mutableListOf<CreatePlaybackSessionRequest>()
        val updates = mutableListOf<UpdatePlaybackSessionRequest>()
        val reports = mutableListOf<ReportPlaybackEventRequest>()
        val stops = mutableListOf<StopPlaybackSessionRequest>()
        var failCreate = false
        var failUpdate = false
        var loseUpdateResponse = false
        var updateGate: CompletableDeferred<Unit>? = null
        var failReport = false
        var failStop = false
        var createGate: CompletableDeferred<Unit>? = null
        var reportGate: CompletableDeferred<Unit>? = null
        var receipt: (ReportPlaybackEventResponse) -> ReportPlaybackEventResponse = { it }
        var stopGate: CompletableDeferred<Unit>? = null
        var stopValue: PlaybackSession? = null
        var missingStopReceipt = false
        var closes = 0
        var reads = 0
        override suspend fun create(request: CreatePlaybackSessionRequest): PlaybackSession {
            creates += request
            createGate?.await()
            if (failCreate) error("ambiguous")
            return value
        }
        override suspend fun get(request: GetPlaybackSessionRequest): PlaybackSession { reads++; return value }
        override suspend fun update(request: UpdatePlaybackSessionRequest): PlaybackSession {
            updates += request
            if (failUpdate) error("ambiguous")
            value = value.copy(transportRevision = 2u, transport = value.transport!!.copy(revision = 2u, startPositionMs = request.positionMs))
            updateGate?.await()
            if (loseUpdateResponse) error("lost response")
            return value
        }
        override suspend fun report(request: ReportPlaybackEventRequest): ReportPlaybackEventResponse {
            reports += request
            reportGate?.await()
            if (failReport) error("ambiguous")
            value = value.copy(lastAcceptedSequence = request.sequence,
                state = if (request.paused) PlaybackState.PAUSED else PlaybackState.PLAYING)
            return receipt(ReportPlaybackEventResponse(request.sequence, value.reportOutcome, value))
        }
        override suspend fun stop(request: StopPlaybackSessionRequest): StopPlaybackSessionResponse {
            stops += request
            stopGate?.await()
            if (failStop) error("ambiguous")
            return StopPlaybackSessionResponse(if (missingStopReceipt) null else stopValue ?:
                value.copy(state = PlaybackState.STOPPED, lastAcceptedSequence = request.finalSequence))
        }
        override fun close() { closes++ }
    }

    private fun TestScope.controller(media: Media, gateway: Gateway) =
        NativePlayback(media.player, gateway, "item", SourceLibraryScope("source", "library"), StandardTestDispatcher(testScheduler)) { MediaItem.EMPTY }

    @Test fun networkRecoveryKeepsPositionAndIntentAndRunsOnceWithoutMutations() = runTest {
        for (resume in listOf(true, false)) {
            val gateway = Gateway()
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent()
            if (!resume) controller.changePlaying(false)
            media.position = 33_000
            val timeout = MediaError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT)
            media.listener.onPlayerError(timeout)
            assertFalse(controller.canFallback)
            media.position = 0
            advanceTimeBy(1001)
            assertEquals(33_000L, media.position)
            assertEquals(resume, media.wanted)
            assertEquals(2, media.prepares)
            media.listener.onPlayerError(timeout)
            advanceTimeBy(2000)
            assertTrue(controller.canFallback)
            assertFalse(controller.message.contains("private"))
            assertEquals(2, media.prepares)
            assertEquals(1, gateway.creates.size)
            assertTrue(gateway.reports.isEmpty() && gateway.updates.isEmpty())
            controller.stop("exit"); runCurrent()
            assertEquals("133000", gateway.stops.single().positionMs)
        }
    }

    @Test fun recoveryHonorsLatestRemotePlayIntentDuringDelay() = runTest {
        for (resume in listOf(false, true)) {
            val gateway = Gateway()
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start(); runCurrent()
            media.listener.onPlayerError(MediaError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT))
            advanceTimeBy(500)
            controller.changePlaying(false)
            if (resume) controller.changePlaying(true)
            assertFalse(media.wanted)
            advanceTimeBy(501)
            assertEquals(2, media.prepares)
            assertEquals(resume, media.wanted)
            assertEquals(listOf(PlaybackEventKind.STARTED), gateway.reports.map { it.kind })
            controller.stop("exit"); runCurrent()
        }
    }

    @Test fun noRecoveryAfterExitOrForDecoderErrors() = runTest {
        for (code in listOf(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED, PlaybackException.ERROR_CODE_DECODING_FAILED)) {
            val gateway = Gateway()
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start(); runCurrent()
            media.listener.onPlayerError(MediaError(code))
            if (code == PlaybackException.ERROR_CODE_DECODING_FAILED) {
                advanceTimeBy(2000)
                assertTrue(controller.canFallback)
            }
            controller.stop("background")
            advanceTimeBy(2000)
            assertEquals(1, media.prepares)
            assertEquals(1, media.releases)
            assertEquals(listOf(PlaybackEventKind.STARTED), gateway.reports.map { it.kind })
        }
    }

    @Test fun creationStartsPlaybackWithoutAnotherPress() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { createGate = gate }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        assertTrue(controller.busy)
        assertEquals("", controller.message)
        assertFalse(media.wanted)
        gate.complete(Unit); runCurrent()
        assertEquals(1, gateway.creates.size)
        assertEquals(1, media.installs)
        assertTrue(media.wanted)
        controller.stop("exit"); runCurrent()
    }

    @Test fun creationRetryRetainsExactBodyAndAuthoritativeResumePolicy() = runTest {
        val gateway = Gateway().apply { failCreate = true }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        assertTrue(controller.canRetryCreate)
        gateway.failCreate = false
        controller.retryCreate(); runCurrent()
        assertEquals(2, gateway.creates.size)
        assertSame(gateway.creates[0], gateway.creates[1])
        assertEquals(PlaybackStartPolicy.RESUME, gateway.creates[0].startPolicy)
        assertNull(gateway.creates[0].positionMs)
        assertEquals(20_000, media.position)
        controller.stop("exit"); runCurrent()
        assertEquals("120000", gateway.stops.single().positionMs)
        assertEquals(1u, gateway.stops.single().finalSequence)
    }

    @Test fun backgroundDuringPreparationNeverInstallsLateMediaAndCleansOwnedSession() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { createGate = gate }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        controller.stop("background")
        gate.complete(Unit); runCurrent()
        assertEquals(0, media.installs)
        assertEquals(1, media.releases)
        assertEquals(1, gateway.closes)
        assertEquals("background", gateway.stops.single().stopReason)
        assertEquals("120000", gateway.stops.single().positionMs)
        assertEquals(120_000L, controller.position)
        assertFalse(controller.active)
        media.start(); runCurrent()
        assertTrue(gateway.reports.isEmpty())
        assertFalse(controller.playing)
    }

    @Test fun lateCreationWithoutAStartPositionNeverReportsZero() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply {
            createGate = gate
            value = value.copy(transport = null)
        }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        controller.stop("background")
        assertFalse(controller.active)
        gate.complete(Unit); runCurrent()
        assertTrue(gateway.stops.isEmpty())
        assertEquals(StopOutcome.LOCAL_ONLY, controller.stopOutcome)
        assertEquals(0, media.installs)
        assertEquals(1, gateway.closes)
    }

    @Test fun eventsAreOrderedBySequenceNotPositionAndHeartbeatsRenewPausedSession() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        media.start(); runCurrent()
        media.position = 30_000
        controller.togglePlay(); runCurrent()
        media.position = 10_000
        controller.togglePlay(); runCurrent()
        controller.togglePlay(); runCurrent()
        advanceTimeBy(15_000); runCurrent()
        assertEquals(listOf(PlaybackEventKind.STARTED, PlaybackEventKind.PAUSED, PlaybackEventKind.RESUMED, PlaybackEventKind.PAUSED, PlaybackEventKind.HEARTBEAT), gateway.reports.map { it.kind })
        assertEquals(listOf(1u, 2u, 3u, 4u, 5u), gateway.reports.map { it.sequence })
        assertEquals(listOf("120000", "130000", "110000", "110000", "110000"), gateway.reports.map { it.positionMs })
        controller.stop("exit"); runCurrent()
    }

    @Test fun localStartAndProgressKeepPlaybackAndControlsUsableWithoutConfirmingHistory() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply {
            value = value.copy(reportOutcome = PlaybackReportOutcome.NOT_SENT)
            reportGate = gate
        }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        controller.changePlaying(false)
        controller.seekTo(155_000)
        controller.changeVolume(.5f)
        assertFalse(media.wanted)
        assertEquals(55_000L, media.position)
        assertEquals(.5f, media.volume)
        gate.complete(Unit); runCurrent()
        assertTrue(controller.historyUnconfirmed)
        assertTrue(controller.canControl)
        controller.changePlaying(true); runCurrent()
        advanceTimeBy(30_001)
        assertEquals(listOf(PlaybackEventKind.STARTED, PlaybackEventKind.PAUSED, PlaybackEventKind.RESUMED,
            PlaybackEventKind.HEARTBEAT, PlaybackEventKind.PROGRESS), gateway.reports.map { it.kind })
        assertTrue(media.playing)
        assertTrue(controller.historyUnconfirmed)
        controller.choose(null); runCurrent()
        assertTrue(controller.canControl)
        assertEquals(2, media.installs)
        assertTrue(controller.historyUnconfirmed)
        controller.stop("exit"); runCurrent()
        assertEquals(StopOutcome.HISTORY_UNCONFIRMED, controller.stopOutcome)
        assertTrue(controller.stopOutcome.released)
        assertTrue(controller.message.contains("Watch history sync runs in the background."))
        assertFalse(controller.cleanupOpen)
        assertEquals(1, gateway.closes)
        assertEquals(6u, gateway.stops.single().finalSequence)
    }

    @Test fun delayedLocalStartAllowsNetworkRecoveryAndHonorsPauseOrExit() = runTest {
        for (exit in listOf(false, true)) {
            val gate = CompletableDeferred<Unit>()
            val gateway = Gateway().apply {
                value = value.copy(reportOutcome = PlaybackReportOutcome.NOT_SENT)
                reportGate = gate
            }
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start(); runCurrent()
            media.position = 33_000
            media.listener.onPlayerError(MediaError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT))
            media.position = 0
            assertTrue(controller.canToggle)
            assertFalse(controller.pauseRequested)
            controller.togglePlay()
            assertTrue(controller.pauseRequested)
            if (exit) controller.stop("background")
            advanceTimeBy(1001)
            assertEquals(if (exit) 1 else 2, media.prepares)
            assertFalse(media.wanted)
            gate.complete(Unit); runCurrent()
            if (!exit) {
                assertTrue(controller.canControl)
                assertEquals(33_000L, media.position)
                assertTrue(controller.historyUnconfirmed)
                gateway.value = gateway.value.copy(reportOutcome = PlaybackReportOutcome.CONFIRMED)
                advanceTimeBy(15_000)
                assertTrue(controller.historyUnconfirmed)
                controller.stop("background"); runCurrent()
            }
            assertEquals(1, gateway.reports.count { it.kind == PlaybackEventKind.STARTED })
            assertEquals("133000", gateway.stops.single().positionMs)
        }
    }

    @Test fun rapidControlsDuringSlowStartKeepLatestIntentAndLeaveRoomForTransport() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply {
            value = value.copy(reportOutcome = PlaybackReportOutcome.NOT_SENT)
            reportGate = gate
        }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        repeat(51) { controller.togglePlay() }
        assertTrue(controller.canControl)
        assertFalse(media.wanted)
        controller.choose(null)
        gate.complete(Unit); runCurrent()
        assertTrue(controller.canControl)
        assertFalse(media.wanted)
        assertEquals(1, gateway.updates.size)
        assertEquals(1, gateway.reports.count { it.kind == PlaybackEventKind.STARTED })
        assertTrue(gateway.reports.size < 32)
        assertEquals(52u, gateway.reports.last().sequence)
        assertEquals(PlaybackEventKind.PAUSED, gateway.reports.last().kind)
        controller.stop("exit"); runCurrent()
        assertEquals(53u, gateway.stops.single().finalSequence)
    }

    @Test fun onlyMatchingStoppedReceiptReleasesWhileProviderCleanupContinues() = runTest {
        for (accepted in listOf(0u, 1u)) {
            val gateway = Gateway().apply {
                stopValue = value.copy(state = PlaybackState.STOPPED, lastAcceptedSequence = accepted,
                    reportOutcome = PlaybackReportOutcome.NOT_SENT, cleanupPending = true)
            }
            val controller = controller(Media(), gateway)
            runCurrent(); controller.stop("exit"); runCurrent()
            assertEquals(accepted == 1u, controller.stopOutcome.released)
            assertEquals(accepted == 0u, controller.cleanupOpen)
            if (accepted == 1u) {
                assertEquals(StopOutcome.SERVER_CLEANUP, controller.stopOutcome)
                assertTrue(controller.message.contains("Watch history sync runs in the background."))
                assertEquals(1, gateway.closes)
            }
            advanceTimeBy(60_001)
            assertEquals(1, gateway.stops.size)
        }
    }

    @Test fun unsafeLocalReceiptsCannotReplaceAuthorityOrRecoverMedia() = runTest {
        val changes = listOf<(PlaybackSession) -> PlaybackSession>(
            { it.copy(sessionId = "other") }, { it.copy(controlCapability = "other") },
            { it.copy(transportRevision = 2u) }, { it.copy(transport = null) },
            { it.copy(selectedSource = PlaybackMediaSource("different", "Other")) },
            { it.copy(state = PlaybackState.READY) }, { it.copy(state = PlaybackState.PAUSED) },
            { it.copy(lastAcceptedSequence = 0u) },
            { it.copy(cleanupPending = true) }, { it.copy(failureCode = PlaybackErrorCode.PROFILE_CHANGED) },
            { it.copy(pendingOperation = PlaybackOperation(null, 1u, PlaybackReportOutcome.PENDING)) },
            { it.copy(reportOutcome = PlaybackReportOutcome.UNCERTAIN) }
        )
        for (change in changes) {
            val gateway = Gateway().apply {
                value = value.copy(reportOutcome = PlaybackReportOutcome.NOT_SENT)
                receipt = { it.copy(session = change(it.session!!)) }
            }
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start()
            media.listener.onPlayerError(MediaError(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED))
            advanceTimeBy(1001)
            assertFalse(controller.canControl)
            assertEquals(1, media.prepares)
            controller.stop("exit"); runCurrent()
            assertEquals("session", gateway.stops.single().sessionId)
            assertEquals("memory-only", gateway.stops.single().controlCapability)
            assertEquals(1u, gateway.stops.single().transportRevision)
        }
    }

    @Test fun uncertainReportStopsMediaAndReadOnlyCheckDoesNotReplayIt() = runTest {
        val gateway = Gateway().apply { failReport = true }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        assertFalse(controller.canControl)
        assertFalse(media.playing)
        controller.checkSession(); runCurrent()
        advanceTimeBy(30_000); runCurrent()
        assertEquals(1, gateway.reads)
        assertEquals(1, gateway.reports.size)
        controller.togglePlay()
        assertFalse(media.playing)
        controller.stop("exit"); runCurrent()
        assertEquals("120000", gateway.stops.single().positionMs)
    }

    @Test fun exitAfterLostUpdateReadsCommittedRevisionBeforeFreezingStop() = runTest {
        for (exitingDuringUpdate in listOf(false, true)) {
            val gate = CompletableDeferred<Unit>()
            val gateway = Gateway().apply { loseUpdateResponse = true; updateGate = gate; failStop = true }
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start(); runCurrent()
            media.position = 42_000
            controller.choose(null); runCurrent()
            if (exitingDuringUpdate) controller.stop("exit")
            gate.complete(Unit); runCurrent()
            if (!exitingDuringUpdate) controller.stop("exit")
            runCurrent()
            val stop = gateway.stops.single()
            assertEquals(2u, stop.transportRevision)
            assertEquals("142000", stop.positionMs)
            assertEquals(2u, stop.finalSequence)
            assertEquals(1, gateway.reads)
            assertEquals(1, gateway.updates.size)
            assertEquals(1, media.installs)
            assertEquals(1, media.releases)
            gateway.failStop = false
            controller.retryStop(); runCurrent()
            assertSame(stop, gateway.stops.last())
            assertEquals(1, gateway.reads)
            assertTrue(controller.stopOutcome.released)
        }
    }

    @Test fun invalidUpdateReadNeverReplacesStopAuthorityAndCanBeRechecked() = runTest {
        val gateway = Gateway().apply { loseUpdateResponse = true }
        val controller = controller(Media(), gateway)
        runCurrent(); controller.choose(null); runCurrent()
        val committed = gateway.value
        gateway.value = committed.copy(controlCapability = "different")
        controller.stop("background"); runCurrent()
        assertTrue(gateway.stops.isEmpty())
        assertTrue(controller.canRecoverStop)
        gateway.value = committed
        controller.checkSession(); runCurrent()
        assertTrue(gateway.stops.isEmpty())
        controller.retryStop(); runCurrent()
        assertEquals(2u, gateway.stops.single().transportRevision)
        assertEquals("memory-only", gateway.stops.single().controlCapability)
        assertEquals("background", gateway.stops.single().stopReason)
        assertEquals(1, gateway.updates.size)
        assertTrue(controller.stopOutcome.released)
    }

    @Test fun transportRetryAndFinalStopRetryKeepExactBodiesAndFrozenPosition() = runTest {
        val gateway = Gateway().apply { failUpdate = true; failStop = true }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        media.position = 12_345
        controller.choose(null); runCurrent()
        gateway.failUpdate = false
        controller.retryTransport(); runCurrent()
        assertSame(gateway.updates[0], gateway.updates[1])
        assertTrue(gateway.updates[0].trackChoices!!.subtitlesOff)
        assertEquals("112345", gateway.updates[0].positionMs)
        controller.stop("back")
        controller.stop("disposed")
        runCurrent()
        assertEquals(1, media.releases)
        assertEquals(1, gateway.stops.size)
        assertEquals(0, gateway.closes)
        assertEquals(StopOutcome.UNCERTAIN, controller.stopOutcome)
        gateway.failStop = false
        controller.retryStop(); runCurrent()
        assertEquals(2, gateway.stops.size)
        assertSame(gateway.stops[0], gateway.stops[1])
        assertEquals("112345", gateway.stops[0].positionMs)
        assertEquals(1, gateway.closes)
    }

    @Test fun unchangedSessionCheckPreservesPauseAndPositionAndBackwardSeekRenegotiatesOnce() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        media.position = 3_000
        controller.checkSession(); runCurrent()
        assertEquals(1, media.installs)
        assertEquals(3_000, media.position)
        assertFalse(media.playing)
        controller.seekBy(-10_000); runCurrent()
        assertEquals("93000", gateway.updates.single().positionMs)
        assertEquals(2, media.installs)
        assertEquals(0, media.position)
        controller.stop("exit"); runCurrent()
    }

    @Test fun exitDuringReportFreezesFinalPositionAndRejectsLateCallbacks() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { reportGate = gate }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        media.position = 42_000
        controller.stop("exit")
        media.start()
        gate.complete(Unit); runCurrent()
        assertFalse(controller.playing)
        assertNull(controller.session)
        assertEquals("142000", gateway.stops.single().positionMs)
        assertEquals(1, gateway.reports.size)
    }

    @Test fun playbackErrorsUseOnlySafeApplicationMessages() {
        assertTrue(playbackFailure(ClientException.Playback(PlaybackErrorCode.PROFILE_REQUIRED)).contains("personal Jellyfin profile"))
        assertFalse(playbackFailure(IllegalStateException("https://private/?cap=secret")).contains("secret"))
        assertFalse(playbackFailure(IllegalStateException("private upstream")).contains("upstream"))
    }

    @Test fun callbacksFromReplacedTransportCannotEndTheNewRevision() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        val oldListener = media.listener
        oldListener.onPlaybackStateChanged(Player.STATE_BUFFERING)
        assertTrue(controller.buffering)
        oldListener.onPlaybackStateChanged(Player.STATE_READY)
        assertFalse(controller.buffering)
        controller.choose(null); runCurrent()
        oldListener.onPlaybackStateChanged(Player.STATE_ENDED)
        oldListener.onIsPlayingChanged(true)
        runCurrent()
        assertTrue(controller.active)
        assertFalse(controller.playing)
        assertTrue(gateway.reports.isEmpty())
        controller.stop("exit"); runCurrent()
    }

    @Test fun queuedTransportNeverDispatchesAfterAnEarlierPersonalReportBecomesUncertain() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { reportGate = gate; failReport = true }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        controller.choose(null)
        gate.complete(Unit); runCurrent()
        assertTrue(gateway.updates.isEmpty())
        assertFalse(controller.canControl)
        assertFalse(controller.canRetryTransport)
        controller.stop("exit"); runCurrent()
    }

    @Test fun absoluteSeekClampsToDurationAndAppliesLogicalOffsetOnlyOnce() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent()
        controller.seekTo(250_123)
        assertEquals(150_123, media.position)
        controller.seekTo(MAX_PLAYBACK_MS)
        assertTrue(controller.completed)
        assertFalse(controller.active)
        controller.stop("exit"); runCurrent()
        assertEquals("500000", gateway.stops.single().positionMs)
        assertEquals("ended", gateway.stops.single().stopReason)
    }

    @Test fun endAndExplicitEndScrubEachFreezeOneStopDespiteLateCallbacks() = runTest {
        for (natural in listOf(true, false)) {
            val gateway = Gateway()
            val media = Media()
            val controller = controller(media, gateway)
            runCurrent(); media.start(); runCurrent()
            if (natural) media.listener.onPlaybackStateChanged(Player.STATE_ENDED)
            else {
                controller.previewAt(500_000)
                advanceTimeBy(100); runCurrent()
                assertTrue(media.seeks.isEmpty())
                assertFalse(controller.completed)
                controller.finishPreview(true)
            }
            media.listener.onPlaybackStateChanged(Player.STATE_ENDED)
            controller.stop("background"); runCurrent()
            assertTrue(controller.completed)
            assertEquals("500000", gateway.stops.single().positionMs)
            assertEquals(StopOutcome.CONFIRMED, controller.stopOutcome)
            assertEquals(1, media.releases)
        }
    }

    @Test fun previewCoalescesFramesRestoresOriginAndReportsOnlyCommittedSeek() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        for (step in 1..12) controller.previewAt(120_000 + SKIP_MS * step)
        assertFalse(media.wanted)
        advanceTimeBy(80); runCurrent()
        assertEquals(listOf(140_000L), media.seeks)
        controller.finishPreview(false)
        assertTrue(media.wanted)
        assertEquals(20_000L, media.position)
        controller.previewAt(340_000)
        controller.finishPreview(true)
        advanceTimeBy(100); runCurrent()
        assertEquals(listOf(PlaybackEventKind.STARTED, PlaybackEventKind.SEEKED), gateway.reports.map { it.kind })
        assertEquals(240_000L, media.position)
        controller.previewAt(400_000)
        advanceTimeBy(90); runCurrent()
        controller.stop("background"); runCurrent()
        assertEquals("340000", gateway.stops.single().positionMs)
        assertFalse(controller.completed)
    }

    @Test fun previewsBeforeTransportOffsetOnlyRenegotiateOnCommit() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.start(); runCurrent()
        controller.previewAt(60_000)
        advanceTimeBy(80); runCurrent()
        assertTrue(media.seeks.isEmpty())
        assertTrue(gateway.updates.isEmpty())
        controller.finishPreview(true); runCurrent()
        assertEquals("60000", gateway.updates.single().positionMs)
        assertTrue(media.wanted)
        controller.stop("exit"); runCurrent()
    }

    @Test fun cleanupPendingRetainsAuthorityUntilReadOnlyConfirmationWithoutReplayingStop() = runTest {
        val gateway = Gateway().apply { stopValue = value.copy(state = PlaybackState.STOPPED, cleanupPending = true) }
        val controller = controller(Media(), gateway)
        runCurrent(); controller.stop("background"); runCurrent()
        assertEquals(StopOutcome.PENDING, controller.stopOutcome)
        assertTrue(controller.canRecoverStop)
        assertEquals(0, gateway.closes)
        gateway.value = gateway.value.copy(state = PlaybackState.STOPPED)
        controller.checkSession(); runCurrent()
        assertEquals(StopOutcome.CONFIRMED, controller.stopOutcome)
        assertEquals(1, gateway.stops.size)
        assertEquals(1, gateway.closes)
        assertNull(controller.session)
    }

    @Test fun stoppedButUnconfirmedPersonalReportIsNotConfirmedCleanup() = runTest {
        val gateway = Gateway().apply { stopValue = value.copy(state = PlaybackState.STOPPED, reportOutcome = PlaybackReportOutcome.UNCERTAIN) }
        val controller = controller(Media(), gateway)
        runCurrent(); controller.stop("exit"); runCurrent()
        assertEquals(StopOutcome.UNCERTAIN, controller.stopOutcome)
        assertTrue(controller.canRecoverStop)
        assertEquals("Playback stopped on this device. The server could not confirm the stop or your watch progress.", controller.message)
        advanceTimeBy(60_000); runCurrent()
        assertEquals(StopOutcome.RECOVERY_EXPIRED, controller.stopOutcome)
        assertEquals("Playback stopped on this device. The server did not confirm the stop before time ran out.", controller.message)
        assertEquals(1, gateway.closes)
        assertNull(controller.session)
        assertFalse(controller.canRecoverStop)
        controller.retryStop(); runCurrent()
        assertEquals(1, gateway.stops.size)
    }

    @Test fun outageAndMissingReceiptNeverCauseAutomaticStopOrPersonalReportReplay() = runTest {
        val gateway = Gateway().apply { failStop = true; failReport = true }
        val controller = controller(Media(), gateway)
        runCurrent(); controller.stop("disposed"); runCurrent()
        advanceTimeBy(15_000); runCurrent()
        assertEquals(1, gateway.stops.size)
        assertTrue(gateway.reports.isEmpty())
        gateway.failStop = false; gateway.missingStopReceipt = true
        controller.retryStop(); runCurrent()
        assertEquals(StopOutcome.UNCERTAIN, controller.stopOutcome)
        assertSame(gateway.stops[0], gateway.stops[1])
        advanceTimeBy(45_000); runCurrent()
        assertEquals(1, gateway.closes)
    }

    @Test fun delayedStopResponseRetainsFixedPositionAndCannotClaimEarlyConfirmation() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { stopGate = gate }
        val media = Media()
        val controller = controller(media, gateway)
        runCurrent(); media.position = 55_123
        controller.stop("back"); runCurrent()
        assertEquals(StopOutcome.PENDING, controller.stopOutcome)
        assertEquals(0, gateway.closes)
        assertFalse(controller.canRecoverStop)
        assertEquals("Playback stopped on this device. Waiting for the server…", controller.message)
        media.position = 0
        media.start()
        advanceTimeBy(10_000); runCurrent()
        assertEquals("155123", gateway.stops.single().positionMs)
        gate.complete(Unit); runCurrent()
        assertEquals(StopOutcome.CONFIRMED, controller.stopOutcome)
        assertEquals("Playback stopped.", controller.message)
        assertEquals(155_123, controller.position)
        assertFalse(controller.playing)
        assertEquals(1, gateway.closes)
    }

    @Test fun fullscreenTransitionsKeepPlayerSessionAndEventSequence() = runTest {
        val gateway = Gateway()
        val media = Media()
        val controller = controller(media, gateway)
        val presentation = PlaybackPresentation()
        runCurrent(); media.start(); runCurrent()
        val session = controller.session
        presentation.fullscreen = true
        assertTrue(presentation.exitFullscreen())
        runCurrent()
        assertSame(session, controller.session)
        assertEquals(1, media.installs)
        assertEquals(0, media.releases)
        assertEquals(listOf(1u), gateway.reports.map { it.sequence })
        controller.stop("exit"); runCurrent()
    }

    @Test fun profileReplacementHidesOldRecoveryAndUnblocksPlayWithoutChangingCleanupDeadline() = runTest {
        val gateway = Gateway().apply { failStop = true }
        val controller = controller(Media(), gateway)
        val recovery = ProfileRecovery<NativePlayback>()
        val owner = recovery.capture()
        runCurrent(); controller.stop("exit"); runCurrent()
        recovery.retain(owner, controller)
        assertTrue(recovery.visible?.cleanupOpen == true)
        advanceTimeBy(20_000); runCurrent()
        recovery.replaceProfile()
        assertNull(recovery.visible)
        assertFalse(recovery.visible?.cleanupOpen == true)
        assertFalse(recovery.owns(owner, controller))
        assertTrue(controller.cleanupOpen)
        assertEquals(0, gateway.closes)
        assertEquals(1, gateway.stops.size)
        advanceTimeBy(39_999); runCurrent()
        assertEquals(0, gateway.closes)
        advanceTimeBy(1); runCurrent()
        assertEquals(StopOutcome.RECOVERY_EXPIRED, controller.stopOutcome)
        assertEquals(1, gateway.closes)
        assertEquals(1, gateway.stops.size)
        assertNull(controller.session)
        assertTrue(gateway.reports.isEmpty())
    }

    @Test fun delayedOldStopReceiptCannotReattachRecoveryToReplacementProfile() = runTest {
        val gate = CompletableDeferred<Unit>()
        val gateway = Gateway().apply { stopGate = gate; failStop = true }
        val controller = controller(Media(), gateway)
        val recovery = ProfileRecovery<NativePlayback>()
        val owner = recovery.capture()
        runCurrent(); controller.stop("exit"); runCurrent()
        recovery.retain(owner, controller)
        recovery.replaceProfile()
        advanceTimeBy(20_000); runCurrent()
        gate.complete(Unit); runCurrent()
        assertEquals(StopOutcome.UNCERTAIN, controller.stopOutcome)
        assertFalse(recovery.retain(owner, controller))
        assertNull(recovery.visible)
        assertFalse(recovery.visible?.cleanupOpen == true)
        assertEquals(0, gateway.closes)
        advanceTimeBy(40_000); runCurrent()
        assertEquals(StopOutcome.RECOVERY_EXPIRED, controller.stopOutcome)
        assertEquals(1, gateway.closes)
        assertEquals(1, gateway.stops.size)
    }
}
