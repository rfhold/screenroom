package org.screenroom.ui

internal const val MAX_PLAYBACK_MS = 922_337_203_685_477L
internal const val SKIP_MS = 10_000L

internal data class TimelineDisplay(val elapsed: String, val total: String, val fraction: Float)

internal fun timelineDisplay(position: Long?, duration: Long?, resume: Int?, runtimeSeconds: UInt?): TimelineDisplay {
    val hint = resume?.takeIf { position == null && it in 1..99 }
    val total = duration ?: runtimeSeconds?.takeIf { it > 0u }?.toLong()?.times(1000L)
    val elapsed = position ?: if (hint != null && total != null) total * hint / 100 else null
    val fraction = when {
        hint != null -> hint / 100f
        total != null && total > 0 && elapsed != null -> (elapsed.toDouble() / total).toFloat()
        else -> 0f
    }
    return TimelineDisplay(elapsed?.let(::playbackTime) ?: hint?.let { "$it%" } ?: "–:––",
        total?.let(::playbackTime) ?: "–:––", fraction.coerceIn(0f, 1f))
}

internal fun playbackMilliseconds(value: String): Long {
    require(value.isNotEmpty() && value.all { it in '0'..'9' })
    return value.toLong().also { require(it in 0..MAX_PLAYBACK_MS) }
}

internal fun logicalPosition(playerPosition: Long, offset: Long): Long =
    Math.addExact(playerPosition.coerceAtLeast(0), offset).coerceAtMost(MAX_PLAYBACK_MS)

internal fun mediaPosition(logical: Long, offset: Long): Long = (logical - offset).coerceAtLeast(0)

internal fun playbackTime(milliseconds: Long): String {
    val seconds = milliseconds.coerceAtLeast(0) / 1000
    return if (seconds >= 3600) "%d:%02d:%02d".format(seconds / 3600, seconds / 60 % 60, seconds % 60)
    else "%d:%02d".format(seconds / 60, seconds % 60)
}

internal class PlaybackLifetime {
    var finalPosition: Long? = null
        private set
    var active = true
        private set
    fun stopBeforeInstall() { active = false }
    fun stop(position: Long): Long {
        active = false
        if (finalPosition == null) finalPosition = position
        return finalPosition!!
    }
}
