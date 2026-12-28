package org.screenroom.ui

import androidx.compose.runtime.*
import kotlinx.coroutines.delay

internal enum class PlayerMenu { VOLUME, TRACKS, SETTINGS }

internal enum class VideoSize(val label: String, val tenths: Int = 10) {
    FIT("Fit"), FILL("Fill"), Z11("Zoom 1.1×", 11), Z12("Zoom 1.2×", 12),
    Z13("Zoom 1.3×", 13), Z14("Zoom 1.4×", 14), Z15("Zoom 1.5×", 15);

    fun extent(pixels: Int) = (pixels * tenths + 5) / 10
}

internal class PlayerChrome {
    var videoSize by mutableStateOf(VideoSize.FIT)
    var visible by mutableStateOf(true)
        private set
    var menu by mutableStateOf<PlayerMenu?>(null)
        private set
    var scrubbing by mutableStateOf(false)
    var interaction by mutableLongStateOf(0)
        private set

    fun reveal() { visible = true; interaction++ }
    /** A hidden stage consumes the first navigation/selection event as reveal only. */
    fun key(): Boolean {
        val hidden = !visible
        reveal()
        return hidden
    }
    fun open(value: PlayerMenu) { menu = value; reveal() }
    fun dismiss(): Boolean {
        if (menu == null) return false
        menu = null; reveal()
        return true
    }
    private fun holds(playing: Boolean, blocked: Boolean) =
        !playing || blocked || menu != null || scrubbing

    suspend fun idle(playing: Boolean, blocked: Boolean) {
        if (holds(playing, blocked)) { visible = true; return }
        val request = interaction
        delay(3000)
        if (request == interaction && !holds(playing, blocked)) visible = false
    }
}

internal data class PlayerToolbarLayout(val separateTracks: Boolean, val targetDp: Int)

internal fun playerToolbarLayout(availableWidthDp: Float, television: Boolean, compact: Boolean = false): PlayerToolbarLayout {
    val preferred = if (television) 56 else 48
    if (compact) return PlayerToolbarLayout(availableWidthDp >= 4 * preferred, preferred)
    val separate = availableWidthDp >= preferred * 7
    val target = if (!separate && availableWidthDp < preferred * 6) 48 else preferred
    return PlayerToolbarLayout(separate, target)
}

internal fun playerMenuIncludesTracks(menu: PlayerMenu, compact: Boolean) =
    menu == PlayerMenu.TRACKS || menu == PlayerMenu.SETTINGS && compact

internal fun playerMessageOnStage(message: String, canControl: Boolean) =
    message.isNotEmpty() && !canControl
