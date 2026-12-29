@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)

package org.screenroom.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.PopupProperties
import androidx.core.view.*
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import org.screenroom.core.PlaybackTrackKind
import org.screenroom.core.PlaybackStartPolicy

private val LocalPlayerControlSize = staticCompositionLocalOf<Dp?> { null }

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
internal fun PlaybackScreen(playback: NativePlayback, item: Title, television: Boolean, presentation: PlaybackPresentation, exit: () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(playback, lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) playback.stop("background")
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer); playback.stop("disposed") }
    }
    val chrome = remember(playback) { PlayerChrome() }
    LaunchedEffect(playback.preview != null) { chrome.scrubbing = playback.preview != null }
    val colors = LocalScreenroomColors.current
    var toolbarHeight by remember { mutableIntStateOf(0) }
    val activity = LocalContext.current.activity()
    DisposableEffect(activity, presentation.fullscreen) {
        val window = activity?.window
        val controller = window?.let { WindowCompat.getInsetsController(it, it.decorView) }
        val bars = WindowInsetsCompat.Type.systemBars()
        val priorBehavior = controller?.systemBarsBehavior
        val wasFullscreen = window?.decorView?.let { ViewCompat.getRootWindowInsets(it)?.isVisible(bars)?.not() } ?: false
        if (presentation.fullscreen) {
            controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller?.hide(bars)
        }
        onDispose {
            if (priorBehavior != null) controller.systemBarsBehavior = priorBehavior
            if (wasFullscreen) controller?.hide(bars) else controller?.show(bars)
        }
    }
    val playFocus = remember { FocusRequester() }
    val backFocus = remember { FocusRequester() }
    val stageFocus = remember { FocusRequester() }
    val anchors = remember { PlayerMenu.entries.associateWith { FocusRequester() } }
    var lastMenu by remember { mutableStateOf<PlayerMenu?>(null) }
    val separateTracks = remember { mutableStateOf(false) }
    val keyboard = LocalInputModeManager.current.inputMode == InputMode.Keyboard
    val windowWidth = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.width.toDp() }
    val windowHeight = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() }
    val compact = !television && minOf(windowWidth, windowHeight) < 600.dp
    val short = compact && windowHeight < 460.dp
    val bufferingInHeader = compact && playback.buffering && playback.canToggle
    val blocked = playback.paused || playback.busy || playback.buffering || playback.failedMedia || !playback.canControl
    LaunchedEffect(chrome.interaction, playback.playing, blocked, chrome.menu, chrome.scrubbing) {
        chrome.idle(playback.playing, blocked)
    }
    LaunchedEffect(chrome.visible, keyboard, playback.canToggle, chrome.menu, compact) {
        val previous = lastMenu
        lastMenu = chrome.menu
        if ((television || keyboard) && chrome.menu == null) {
            when {
                !chrome.visible -> stageFocus.requestFocus()
                previous != null -> {
                    val target = if (previous == PlayerMenu.TRACKS && !separateTracks.value) PlayerMenu.SETTINGS else previous
                    anchors.getValue(target).requestFocus()
                }
                playback.canToggle -> playFocus.requestFocus()
                else -> backFocus.requestFocus()
            }
        }
    }
    fun back() {
        chrome.reveal()
        if (!playback.finishPreview(false) && !chrome.dismiss() && !presentation.exitFullscreen()) { playback.stop("exit"); exit() }
    }
    Box(Modifier.fillMaxSize().background(Color.Black)
        .pointerInput(chrome) {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    if (event.type == PointerEventType.Move || event.type == PointerEventType.Press) {
                        chrome.reveal()
                    }
                }
            }
        }
        .onPreviewKeyEvent { event ->
            if (event.type != KeyEventType.KeyDown) false
            else {
                val hidden = chrome.key()
                when (event.key) {
                    Key.Back, Key.Escape -> { back(); true }
                    Key.Spacebar -> { playback.togglePlay(); true }
                    else -> playback.handleMediaKey(event.key) || hidden
                }
            }
        }.focusRequester(stageFocus).focusable(!chrome.visible).semantics {
            if (!chrome.visible) {
                contentDescription = "Show playback controls"
                onClick("Show playback controls") { chrome.reveal(); true }
            }
        }) {
        // This slot and its allocation never depend on chrome, menus or fullscreen.
        val safe = WindowInsets.safeDrawing.asPaddingValues()
        val density = LocalDensity.current
        val direction = LocalLayoutDirection.current
        if (playback.active) AndroidView(
            factory = { context -> PlayerView(context).apply {
                useController = false
                isFocusable = false
                isFocusableInTouchMode = false
                resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
                player = playback.player
                subtitleView?.let { captions ->
                    (captions.parent as ViewGroup).removeView(captions)
                    addView(captions, FrameLayout.LayoutParams(-1, -1))
                    captions.setBottomPaddingFraction(.04f)
                }
                addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ ->
                    (view as PlayerView).sizeVideo(chrome.videoSize)
                }
                keepScreenOn = true
            } },
            modifier = Modifier.fillMaxSize(),
            update = {
                it.player = playback.player
                it.sizeVideo(chrome.videoSize)
                it.keepScreenOn = !playback.paused && playback.active
                it.subtitleView?.apply { with(density) {
                    setPadding(safe.calculateLeftPadding(direction).roundToPx(), safe.calculateTopPadding().roundToPx(),
                        safe.calculateRightPadding(direction).roundToPx(),
                        maxOf(safe.calculateBottomPadding().roundToPx(), if (chrome.visible) toolbarHeight else 0))
                } }
            },
            onRelease = { it.player = null; it.keepScreenOn = false })
        AnimatedVisibility(chrome.visible, Modifier.fillMaxSize(), enter = fadeIn(tween(150)), exit = fadeOut(tween(180))) {
            Spacer(Modifier.fillMaxSize().background(Brush.verticalGradient(
                0f to Color.Black.copy(alpha = .75f), .25f to Color.Transparent,
                .45f to Color.Transparent, .85f to Color.Black.copy(alpha = .8f), 1f to Color.Black)))
        }
        if (compact) AnimatedVisibility(chrome.visible, Modifier.align(Alignment.Center),
            enter = fadeIn(tween(150)), exit = fadeOut(tween(180))) {
            val obscured = chrome.menu != null || chrome.scrubbing || !playback.canToggle
            Box(Modifier.offset(y = if (short) (-16).dp else 0.dp)
                .alpha(if (obscured) 0f else 1f)
                .then(if (obscured) Modifier.clearAndSetSemantics {} else Modifier)
                .focusGroup()) {
                CompositionLocalProvider(LocalPlayerControlSize provides 60.dp) {
                    Transport(playback, chrome, playFocus, television, compact = true, enabled = !obscured)
                }
            }
        }
        if (playback.active && playback.preview == null && (playback.busy || playback.buffering) && !bufferingInHeader) {
            PlaybackProgress(Modifier.align(Alignment.Center))
        }
        if (playerMessageOnStage(playback.message, playback.canControl) && (!playback.active || !playback.busy && !playback.buffering)) {
            Column(Modifier.align(Alignment.Center).widthIn(max = 440.dp).padding(24.dp)
                .background(Color.Black.copy(alpha = .8f), RoundedCornerShape(8.dp)).padding(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (playback.failedMedia || playback.canRetryCreate || playback.canRetryTransport) DotIcon(PlayerSymbol.ERROR, Modifier.size(36.dp))
                BasicText(playback.message, Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    style = TextStyle(color = colors.bright, fontSize = 15.sp))
            }
        }
        AnimatedVisibility(chrome.visible, Modifier.align(Alignment.TopCenter).fillMaxWidth(),
            enter = fadeIn(tween(150)), exit = fadeOut(tween(180))) {
            Row(Modifier.fillMaxWidth()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(horizontal = if (television) 24.dp else 8.dp, vertical = 8.dp)
                .focusGroup(), verticalAlignment = Alignment.CenterVertically) {
                PlayerButton(PlayerSymbol.BACK, if (presentation.fullscreen) "Exit fullscreen" else "Back to details", television,
                    Modifier.focusRequester(backFocus), enabled = chrome.visible, click = ::back)
                BasicText(item.title, Modifier.weight(1f).padding(horizontal = 12.dp), style = BodyStyle.copy(color = colors.bright, fontSize = if (television) 21.sp else 17.sp, fontWeight = FontWeight.SemiBold),
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (bufferingInHeader) PlaybackProgress()
                if (playback.preview != null && keyboardNavigation()) PlayerText("Select to seek · Back to cancel")
            }
        }
        AnimatedVisibility(chrome.visible, Modifier.align(Alignment.BottomCenter).fillMaxWidth(),
            enter = fadeIn(tween(150)), exit = fadeOut(tween(180))) {
            Column(Modifier.fillMaxWidth()
                .onSizeChanged { toolbarHeight = it.height }
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                .padding(horizontal = if (television && windowWidth >= 400.dp) 28.dp else 12.dp, vertical = if (short) 0.dp else 12.dp)
                .focusGroup()) {
                PlaybackSeekBar(playback, item, television, chrome)
                BoxWithConstraints(Modifier.fillMaxWidth()) {
                val layout = playerToolbarLayout(maxWidth.value, television, compact)
                SideEffect { separateTracks.value = layout.separateTracks }
                CompositionLocalProvider(LocalPlayerControlSize provides layout.targetDp.dp) {
                Row(Modifier.fillMaxWidth().focusGroup(), verticalAlignment = Alignment.CenterVertically) {
                    if (!compact) {
                        Transport(playback, chrome, playFocus, television)
                        Spacer(Modifier.weight(1f))
                    }
                    Row(if (compact) Modifier.fillMaxWidth() else Modifier, horizontalArrangement = when {
                        short -> Arrangement.End
                        compact -> Arrangement.SpaceEvenly
                        else -> Arrangement.Start
                    }) {
                    PlayerMenuAnchor(PlayerMenu.VOLUME, if (playback.volume == 0f) PlayerSymbol.MUTED else PlayerSymbol.VOLUME,
                        if (playback.volume == 0f) "Volume, muted" else "Volume, ${(playback.volume * 100).toInt()} percent", playback, chrome, television, anchors)
                    if (layout.separateTracks) PlayerMenuAnchor(PlayerMenu.TRACKS, PlayerSymbol.TRACKS, "Audio and subtitles", playback, chrome, television, anchors)
                    PlayerMenuAnchor(PlayerMenu.SETTINGS, PlayerSymbol.SETTINGS,
                        if (layout.separateTracks) "Playback settings" else "Playback settings, audio and subtitles",
                        playback, chrome, television, anchors, compact = !layout.separateTracks)
                    PlayerButton(if (presentation.fullscreen) PlayerSymbol.EXIT_FULLSCREEN else PlayerSymbol.FULLSCREEN,
                        if (presentation.fullscreen) "Exit fullscreen" else "Enter fullscreen", television, enabled = chrome.visible, selected = presentation.fullscreen) {
                        chrome.reveal(); presentation.fullscreen = !presentation.fullscreen
                    }
                    }
                } } }
            }
        }
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
private fun Transport(playback: NativePlayback, chrome: PlayerChrome, playFocus: FocusRequester,
    television: Boolean, compact: Boolean = false, enabled: Boolean = playback.canToggle && chrome.visible) {
    Row(horizontalArrangement = Arrangement.spacedBy(if (compact) 22.dp else 0.dp)) {
        PlayerButton(PlayerSymbol.REWIND, "Back 10 seconds", television, enabled = enabled && playback.canControl, circular = compact) {
            chrome.reveal(); playback.seekBy(-SKIP_MS)
        }
        PlayerButton(if (playback.pauseRequested) PlayerSymbol.PLAY else PlayerSymbol.PAUSE, if (playback.pauseRequested) "Play" else "Pause", television,
            Modifier.focusRequester(playFocus), enabled = enabled, circular = compact) { chrome.reveal(); playback.togglePlay() }
        PlayerButton(PlayerSymbol.FORWARD, "Forward 10 seconds", television, enabled = enabled && playback.canControl, circular = compact) {
            chrome.reveal(); playback.seekBy(SKIP_MS)
        }
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
private fun NativePlayback.handleMediaKey(key: Key): Boolean {
    when (key) {
        Key.MediaPlayPause -> togglePlay()
        Key.MediaPlay -> changePlaying(true)
        Key.MediaPause -> changePlaying(false)
        Key.MediaStop -> stop("remote")
        Key.MediaRewind -> seekBy(-SKIP_MS)
        Key.MediaFastForward -> seekBy(SKIP_MS)
        else -> return false
    }
    return true
}

@Composable
private fun PlaybackProgress(modifier: Modifier = Modifier) {
    Box(modifier.testTag("playback-progress").semantics {
        contentDescription = "Loading video"
        liveRegion = LiveRegionMode.Polite
        progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
    }) { DotActivity() }
}

@Composable
private fun PlayerText(text: String, size: Int = 14) {
    BasicText(text, style = BodyStyle.copy(color = LocalScreenroomColors.current.text, fontSize = size.sp, lineHeight = (size + 5).sp))
}

@Composable
private fun PlayerButton(symbol: PlayerSymbol, label: String, television: Boolean, modifier: Modifier = Modifier,
    enabled: Boolean = true, selected: Boolean = false, circular: Boolean = false, click: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val show = keyboardNavigation() && focused
    val transport = symbol in listOf(PlayerSymbol.PLAY, PlayerSymbol.PAUSE, PlayerSymbol.REWIND, PlayerSymbol.FORWARD)
    val shape = if (circular) androidx.compose.foundation.shape.CircleShape else RoundedCornerShape(9.dp)
    TooltipBox(positionProvider = TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { PlayerText(label, 12) } }, state = rememberTooltipState()) {
        Box(modifier.size(LocalPlayerControlSize.current ?: if (television) 56.dp else 48.dp).onFocusChanged { focused = it.isFocused }
            .then(if (circular) Modifier.background(Color.Black.copy(alpha = .63f), shape) else Modifier)
            .dotControl(show, shape, outlined = true)
            .semantics { contentDescription = label; this.selected = selected }
            .clickable(enabled = enabled, role = Role.Button, onClick = click), contentAlignment = Alignment.Center) {
            DotIcon(symbol, Modifier.size(when {
                transport -> if (television || circular) 40.dp else 36.dp
                television -> 31.dp
                else -> 26.dp
            }).alpha(if (enabled) 1f else .5f))
            if (selected) SelectionDot(Modifier.align(Alignment.BottomCenter).padding(bottom = 3.dp))
        }
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
private fun PlayerMenuAnchor(menu: PlayerMenu, symbol: PlayerSymbol, label: String, playback: NativePlayback,
    chrome: PlayerChrome, television: Boolean, anchors: Map<PlayerMenu, FocusRequester>, compact: Boolean = false) {
    val size = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.toSize().toDpSize() }
    val menuHeight = (size.height * .58f).coerceAtMost(420.dp)
    val menuWidth = (size.width - 32.dp).coerceIn(0.dp, 360.dp)
    Box {
        PlayerButton(symbol, label, television, Modifier.focusRequester(anchors.getValue(menu)), enabled = chrome.visible, selected = chrome.menu == menu) {
            playback.finishPreview(false)
            if (chrome.menu == menu) chrome.dismiss() else chrome.open(menu)
        }
        DropdownMenu(expanded = chrome.menu == menu, onDismissRequest = { chrome.dismiss() },
            containerColor = LocalScreenroomColors.current.raised.copy(alpha = .97f), shape = RoundedCornerShape(16.dp),
            modifier = Modifier.width(menuWidth).heightIn(max = menuHeight).onPreviewKeyEvent {
                if (it.type != KeyEventType.KeyDown) false
                else if (it.key == Key.Escape) chrome.dismiss() else playback.handleMediaKey(it.key)
            },
            properties = PopupProperties(focusable = true, dismissOnBackPress = true, dismissOnClickOutside = true)) {
            if (playerMenuIncludesTracks(menu, compact)) TrackMenuChoices(playback)
            when (menu) {
                PlayerMenu.VOLUME -> {
                    MenuChoice(if (playback.volume == 0f) "Unmute" else "Mute", enabled = playback.canControl, selected = playback.volume == 0f) {
                        playback.changeVolume(if (playback.volume == 0f) 1f else 0f)
                    }
                    Box(Modifier.padding(horizontal = 16.dp)) { PlayerText("Volume ${(playback.volume * 100).toInt()}%") }
                    var focused by remember { mutableStateOf(false) }
                    Slider(playback.volume, { playback.changeVolume(it); chrome.reveal() }, enabled = playback.canControl,
                        modifier = Modifier.padding(horizontal = 16.dp).onFocusChanged { focused = it.isFocused }
                            .dotControl(focused && keyboardNavigation(), outlined = true).sliderNavigation()
                            .semantics { contentDescription = "Volume" }, colors = playerSlider(),
                        thumb = { Playhead(volume = true) }, track = { DotMeter(it.value, volume = true) })
                }
                PlayerMenu.TRACKS -> Unit
                PlayerMenu.SETTINGS -> {
                    Box(Modifier.padding(12.dp).semantics { heading() }) { PlayerText("Video size") }
                    VideoSize.entries.forEach { size ->
                        MenuChoice(size.label, selected = chrome.videoSize == size) {
                            chrome.videoSize = size
                            chrome.dismiss()
                        }
                    }
                    if (playback.canRetryCreate) MenuChoice("Retry playback") { playback.retryCreate() }
                    if (playback.active && playback.session != null) MenuChoice("Check playback status", enabled = !playback.busy) { playback.checkSession() }
                    if (playback.canRetryTransport) MenuChoice("Retry playback change") { playback.retryTransport() }
                    if (playback.canFallback) MenuChoice("Try compatible playback") { playback.fallback() }
                    if (playback.cleanupOpen) {
                        MenuChoice("Retry stop", enabled = playback.canRecoverStop) { playback.retryStop() }
                        MenuChoice("Check stop status", enabled = playback.canRecoverStop) { playback.checkSession() }
                    }
                    MenuChoice("Stop playback", enabled = playback.active) { playback.stop("controls") }
                    if (playback.active && playback.historyUnconfirmed) {
                        PlayerText("Watch history sync runs in the background.", 12)
                    }
                    if (playback.message.isNotEmpty()) {
                        Box(Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
                            PlayerText(playback.message, 12)
                        }
                    }
                }
            }
            MenuChoice("Close menu") { chrome.dismiss() }
        }
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
private fun PlayerView.sizeVideo(size: VideoSize) {
    if (width == 0 || height == 0) return
    val frame = findViewById<AspectRatioFrameLayout>(androidx.media3.ui.R.id.exo_content_frame)
    val mode = if (size == VideoSize.FILL) AspectRatioFrameLayout.RESIZE_MODE_ZOOM else AspectRatioFrameLayout.RESIZE_MODE_FIT
    if (resizeMode != mode) resizeMode = mode
    val w = size.extent(width)
    val h = size.extent(height)
    if (frame.layoutParams.width != w || frame.layoutParams.height != h)
        frame.layoutParams = FrameLayout.LayoutParams(w, h, Gravity.CENTER)
}

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
private fun TrackMenuChoices(playback: NativePlayback) {
    for (kind in listOf(PlaybackTrackKind.AUDIO, PlaybackTrackKind.SUBTITLE)) {
        Box(Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { heading() }) {
            PlayerText(if (kind == PlaybackTrackKind.AUDIO) "Audio" else "Subtitles")
        }
        val tracks = playback.session?.tracks?.filter { it.kind == kind }.orEmpty()
        if (kind == PlaybackTrackKind.SUBTITLE) MenuChoice("Off", enabled = playback.canControl, selected = tracks.none { it.selected }) { playback.choose(null) }
        if (kind == PlaybackTrackKind.AUDIO && tracks.isEmpty()) Box(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
            PlayerText("No audio tracks to choose from.", 12)
        }
        tracks.forEachIndexed { index, track ->
            val medium = if (kind == PlaybackTrackKind.AUDIO) "Audio" else "Subtitle"
            val name = track.displayName.ifBlank { "$medium track ${index + 1}" }
            MenuChoice(listOfNotNull(name, track.language?.takeIf { it.isNotBlank() }, "Unavailable".takeUnless { track.available })
                .distinct().joinToString(" · "),
                enabled = playback.canControl && track.available, selected = track.selected) { playback.choose(track) }
        }
    }
}

@Composable
private fun MenuChoice(label: String, enabled: Boolean = true, selected: Boolean = false, click: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    DropdownMenuItem(text = { PlayerText(label, 16) }, onClick = click, enabled = enabled,
        modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp).heightIn(min = 48.dp).onFocusChanged { focused = it.isFocused }
            .dotControl(keyboardNavigation() && focused, RoundedCornerShape(10.dp), outlined = true)
            .alpha(if (enabled) 1f else .6f)
            .semantics { this.selected = selected },
        trailingIcon = { if (selected) SelectionDot() })
}

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
internal fun StopRecoveryActions(playback: NativePlayback, allowed: () -> Boolean = { true }) {
    if (playback.cleanupOpen) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Action("Retry stop", enabled = playback.canRecoverStop) { if (allowed()) playback.retryStop() }
        Action("Check stop status", enabled = playback.canRecoverStop) { if (allowed()) playback.checkSession() }
    }
}

@Composable
private fun playerSlider() = SliderDefaults.colors(thumbColor = LocalScreenroomColors.current.cream,
    activeTrackColor = LocalScreenroomColors.current.accent, inactiveTrackColor = Color.White.copy(alpha = .4f))

@Composable
private fun Playhead(volume: Boolean = false) {
    val colors = LocalScreenroomColors.current
    Canvas(Modifier.size(24.dp)) {
        drawCircle(Color(0xFF111114))
        drawCircle(if (volume) colors.accent else colors.error, 9.dp.toPx())
    }
}

@Composable
private fun Modifier.sliderNavigation(): Modifier {
    val manager = LocalFocusManager.current
    return onPreviewKeyEvent {
        when (it.key) {
            Key.DirectionUp, Key.DirectionDown -> {
                if (it.type == KeyEventType.KeyDown) manager.moveFocus(if (it.key == Key.DirectionUp) FocusDirection.Up else FocusDirection.Down)
                true
            }
            else -> false
        }
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
@Composable
private fun PlaybackSeekBar(playback: NativePlayback, item: Title, television: Boolean, chrome: PlayerChrome) {
    val duration = playback.duration
    val preview = playback.preview
    var focused by remember { mutableStateOf(false) }
    val position = preview ?: playback.position.takeIf { playback.session?.transport != null || !playback.active }
    val display = timelineDisplay(position, duration, item.progress.takeIf { playback.startPolicy == PlaybackStartPolicy.RESUME },
        item.record.runtime?.seconds)
    val fraction = display.fraction
    val interactions = remember(playback) { MutableInteractionSource() }
    LaunchedEffect(interactions) {
        interactions.interactions.collect { if (it is DragInteraction.Cancel) playback.finishPreview(false) }
    }
    val labelWidth = if (television) 110.dp else 80.dp
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
    Box(Modifier.width(labelWidth), contentAlignment = Alignment.CenterEnd) {
        if (display.elapsed.all { it.isDigit() || it == ':' }) ElapsedDigits(display.elapsed, television)
        else PlayerText(display.elapsed)
    }
    BoxWithConstraints(Modifier.weight(1f).height(48.dp)) {
    Slider(
        value = fraction,
        interactionSource = interactions,
        onValueChange = { if (duration != null) playback.previewAt((it.toDouble() * duration).toLong()); chrome.reveal() },
        onValueChangeFinished = {
            playback.finishPreview(true); chrome.reveal()
        },
        enabled = playback.canControl && duration != null && duration > 0 && chrome.visible,
        colors = playerSlider(),
        thumb = {
            Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
                Playhead()
            }
        },
        track = { DotMeter(it.value) },
        modifier = Modifier.fillMaxWidth().height(48.dp).semantics {
            contentDescription = "Playback position"
            stateDescription = display.elapsed
        }
            .onFocusChanged {
                if (focused && !it.isFocused) playback.finishPreview(false)
                focused = it.isFocused
            }.dotControl(focused && keyboardNavigation(), outlined = true).sliderNavigation()
            .onPreviewKeyEvent {
                when (it.key) {
                    Key.DirectionLeft, Key.DirectionRight -> {
                        if (it.type == KeyEventType.KeyDown) {
                            chrome.reveal()
                            playback.previewAt((playback.preview ?: playback.position) + if (it.key == Key.DirectionLeft) -SKIP_MS else SKIP_MS)
                        }
                        true
                    }
                    Key.DirectionCenter, Key.Enter -> {
                        if (it.type == KeyEventType.KeyDown) playback.finishPreview(true)
                        true
                    }
                    else -> false
                }
            })
    if (preview != null || focused && keyboardNavigation()) {
        Column(Modifier.align(Alignment.Center).wrapContentSize(unbounded = true)
            .offset(x = (maxWidth - 24.dp) * (fraction - .5f), y = (-42).dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            Box(Modifier.background(Color(0xF7111114), RoundedCornerShape(8.dp)).padding(horizontal = 12.dp, vertical = 8.dp)) {
                PlayerText(display.elapsed, 16)
            }
            repeat(3) {
                Spacer(Modifier.padding(top = 3.dp).size(3.dp).background(Color(0xFFFAF5EB), androidx.compose.foundation.shape.CircleShape))
            }
        }
    }
    }
    Box(Modifier.width(labelWidth)) {
        PlayerText(display.total, if (television) 18 else 14)
    }
    }
}
