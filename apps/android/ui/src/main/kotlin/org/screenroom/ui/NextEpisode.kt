@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package org.screenroom.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.*
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive

internal class Autoplay {
    var remaining by mutableIntStateOf(10)
        private set
    private var dismissed = false

    fun cancel() { dismissed = true }
    fun start(current: () -> Boolean, play: () -> Unit) {
        if (dismissed || !current()) return
        cancel()
        play()
    }
    suspend fun countdown(current: () -> Boolean, play: () -> Unit) {
        while (remaining > 0 && !dismissed && current()) {
            delay(1000)
            remaining--
        }
        if (remaining == 0) start(current, play)
    }
}

@Composable
internal fun EpisodePlayback(
    playback: NativePlayback, item: Title, library: String, television: Boolean,
    presentation: PlaybackPresentation, current: () -> Boolean, exit: () -> Unit, play: (Title) -> Unit,
) {
    val store = LocalCore.current
    val scope = store.requestScope(library)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val autoplay = remember { Autoplay() }
    val episode = item.kind == "Episode"
    var next by remember { mutableStateOf<Title?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(false) }
    var retry by remember { mutableIntStateOf(0) }
    LaunchedEffect(scope, retry) {
        if (!episode) return@LaunchedEffect
        failed = false
        try {
            next = coreRequest { store.client.nextEpisode(item.id, scope) }?.ui()
            loaded = true
        } catch (_: CancellationException) { currentCoroutineContext().ensureActive(); failed = true }
        catch (_: Exception) { failed = true }
    }
    DisposableEffect(lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP || (event == Lifecycle.Event.ON_PAUSE && playback.completed)) {
                autoplay.cancel()
                if (playback.completed && current()) exit()
            }
        }
        lifecycle.addObserver(observer)
        onDispose { autoplay.cancel(); lifecycle.removeObserver(observer) }
    }
    if (!episode || !playback.completed || !playback.stopOutcome.released) {
        PlaybackScreen(playback, item, television, presentation, exit)
        return
    }
    SideEffect { presentation.fullscreen = false }
    val candidate = next
    fun available() = current() && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
    fun dismiss() { autoplay.cancel(); exit() }
    val automatic = LocalAccount.current.view.effective?.autoplay != "off"
    LaunchedEffect(loaded, automatic) {
        if (!available() || loaded && candidate == null) exit()
        else if (automatic && candidate != null) autoplay.countdown(::available) { play(candidate) }
    }
    val entry = remember { FocusRequester() }
    val keyboard = keyboardNavigation()
    LaunchedEffect(keyboard, loaded, failed) { if (keyboard) entry.requestFocus() }
    Box(Modifier.fillMaxSize().background(LocalScreenroomColors.current.background).safeDrawingPadding()
        .onPreviewKeyEvent {
            if (it.type == KeyEventType.KeyDown && it.key in listOf(Key.Back, Key.Escape)) {
                dismiss(); true
            } else false
        }, contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Heading("Next episode", small = true)
            if (playback.stopOutcome != StopOutcome.CONFIRMED) Label(playback.message, muted = true)
            when {
                candidate != null -> {
                    Heading(candidate.title)
                    Label(candidate.meta, muted = true)
                    if (automatic) {
                        Label("Playing in ${autoplay.remaining} seconds")
                        DotLevel(autoplay.remaining / 10f)
                    }
                    Action("Play now", Modifier.focusRequester(entry), icon = Symbol.PLAY, primary = true) {
                        autoplay.start(::available) { play(candidate) }
                    }
                }
                failed -> {
                    Label("Could not load the next episode.")
                    Action("Retry", Modifier.focusRequester(entry)) { retry++ }
                }
                else -> DotActivity()
            }
            Action("Back to season", if (candidate == null && !failed) Modifier.focusRequester(entry) else Modifier,
                icon = Symbol.BACK, click = ::dismiss)
        }
    }
}
