package org.screenroom.ui

import org.screenroom.core.*

internal interface PlaybackGateway {
    suspend fun create(request: CreatePlaybackSessionRequest): PlaybackSession
    suspend fun get(request: GetPlaybackSessionRequest): PlaybackSession
    suspend fun update(request: UpdatePlaybackSessionRequest): PlaybackSession
    suspend fun report(request: ReportPlaybackEventRequest): ReportPlaybackEventResponse
    suspend fun stop(request: StopPlaybackSessionRequest): StopPlaybackSessionResponse
    fun close()
}

internal class CorePlaybackGateway(private val client: Client) : PlaybackGateway {
    override suspend fun create(request: CreatePlaybackSessionRequest) =
        requireNotNull(coreRequest { client.createPlaybackSession(request) }.session)
    override suspend fun get(request: GetPlaybackSessionRequest) =
        requireNotNull(coreRequest { client.getPlaybackSession(request) }.session)
    override suspend fun update(request: UpdatePlaybackSessionRequest) =
        requireNotNull(coreRequest { client.updatePlaybackSession(request) }.session)
    override suspend fun report(request: ReportPlaybackEventRequest) = coreRequest { client.reportPlaybackEvent(request) }
    override suspend fun stop(request: StopPlaybackSessionRequest) = coreRequest { client.stopPlaybackSession(request) }
    override fun close() { client.cancelAll(); client.close() }
}

internal fun playbackFailure(error: Exception): String = when ((error as? ClientException.Playback)?.code) {
    PlaybackErrorCode.PROFILE_REQUIRED -> "Link your personal Jellyfin profile in Settings before you play this title."
    PlaybackErrorCode.PROFILE_CHANGED -> "Your Jellyfin profile changed. Return to title details to play again."
    PlaybackErrorCode.SOURCE_UNAVAILABLE -> "The server for this title is unavailable."
    PlaybackErrorCode.ITEM_UNAVAILABLE -> "This title is not available to play."
    PlaybackErrorCode.UNSUPPORTED_MEDIA -> "This device cannot play this media format."
    PlaybackErrorCode.TRANSCODING_UNAVAILABLE -> "Compatible playback is unavailable on this server."
    PlaybackErrorCode.PLAYBACK_AUTHORIZATION_UNAVAILABLE -> "The server could not verify playback access for your Jellyfin profile."
    PlaybackErrorCode.PLAYBACK_CONFLICT -> "Choose the title from a specific library or stop the other playback session."
    PlaybackErrorCode.SESSION_EXPIRED -> "This playback session expired. Return to title details to play again."
    PlaybackErrorCode.CAPACITY_EXHAUSTED -> "Too many titles are playing. Stop another session and try again."
    PlaybackErrorCode.OPERATION_CONFLICT -> "Could not make that playback change. Check playback status in Settings."
    else -> "Could not confirm playback. Retry in Settings without opening another session."
}
