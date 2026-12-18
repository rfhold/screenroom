package org.screenroom.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.*
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize

internal enum class Symbol(val path: String) {
    HOME("M3 10L12 3L21 10V20H15V14H9V20H3Z"),
    SEARCH("M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21"),
    LIBRARIES("M3 4H7V20H3ZM10 4V20M14 5L18 4L22 19L18 20Z"),
    PROFILE("M16 8A4 4 0 1 1 8 8A4 4 0 1 1 16 8M4 21C4 13 20 13 20 21"),
    REFRESH("M20 10A8 8 0 1 0 19 16M20 4V10H14"),
    FILTER("M3 8H7M11 8H21M3 16H13M17 16H21M7 6H11V10H7ZM13 14H17V18H13Z"),
    CLOSE("M6 6L18 18M18 6L6 18"),
    BACK("M20 12H4M11 5L4 12L11 19"),
    RIGHT("M9 6L15 12L9 18"),
    DOWN("M6 9L12 15L18 9"),
    UP("M6 15L12 9L18 15"),
    PLAY("M6 4L20 12L6 20Z"),
}

@Composable
internal fun Glyph(symbol: Symbol, color: Color, modifier: Modifier = Modifier) {
    val path = remember(symbol) { PathParser().parsePathString(symbol.path).toPath() }
    Canvas(modifier.size(24.dp)) {
        withTransform({ scale(size.width / 24, size.height / 24, Offset.Zero) }) {
            if (symbol == Symbol.PLAY) drawPath(path, color)
            drawPath(path, color, style = Stroke(1.8f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

@Composable
internal fun Slate(modifier: Modifier = Modifier) {
    val colors = LocalScreenroomColors.current
    val paths = remember {
        listOf(
            "M216 448H808V692Q808 784 716 784H308Q216 784 216 692Z",
            "M216 448V376Q216 296 296 296H728Q808 296 808 376V420Q808 448 780 448Z",
            "M282 418L348 324H442L376 418Z M610 418L676 324H758L692 418Z",
            "M442 418L508 324H610L544 418Z"
        ).map { PathParser().parsePathString(it).toPath() }
    }
    Canvas(modifier.size(40.dp)) {
        withTransform({ scale(size.width / 896, size.height / 896, Offset.Zero); translate(-64f, -32f) }) {
            drawPath(paths[0], colors.cream)
            withTransform({ rotate(-14f, Offset(216f, 448f)) }) {
                drawPath(paths[1], colors.cream)
                drawPath(paths[2], colors.background)
                drawPath(paths[3], colors.accent)
            }
        }
    }
}

internal fun Modifier.focusRing(show: Boolean): Modifier = if (!show) this else drawBehind {
    val gap = 3.5.dp.toPx()
    val radius = CornerRadius(10.dp.toPx() + gap)
    val start = Offset(-gap, -gap)
    val bounds = Size(size.width + gap * 2, size.height + gap * 2)
    drawRoundRect(Color(0xff101113), start, bounds, radius, Stroke(6.dp.toPx()))
    drawRoundRect(Color.White, start, bounds, radius, Stroke(3.dp.toPx()))
}

@Composable
internal fun keyboardNavigation() = LocalTelevision.current || LocalInputModeManager.current.inputMode == InputMode.Keyboard

internal enum class Destination(val title: String, val icon: Symbol) {
    HOME("Home", Symbol.HOME), SEARCH("Search", Symbol.SEARCH),
    LIBRARIES("Libraries", Symbol.LIBRARIES), PROFILE("Profile", Symbol.PROFILE)
}

@Composable
internal fun CatalogNavigation(
    current: Destination, library: String, expanded: Boolean, status: String,
    entry: FocusRequester, fromContent: () -> Boolean, expand: () -> Unit, leave: () -> Unit, refresh: () -> Unit,
    select: (Destination) -> Unit, openLibrary: (String) -> Unit
) {
    val tv = LocalTelevision.current
    val colors = LocalScreenroomColors.current
    val scroll = rememberScrollState()
    val toggle = if (expanded) "Collapse sidebar" else "Expand sidebar"
    val menuFocus = remember { FocusRequester() }
    val keyboard = keyboardNavigation()
    val size = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.toSize().toDpSize() }
    LaunchedEffect(expanded) {
        scroll.scrollTo(0)
        if (!tv && expanded && keyboard) menuFocus.requestFocus()
    }
    val rail = if (tv) {
        val width = (size.width * .19f).coerceIn(180.dp, 260.dp)
        Modifier.width(if (expanded) width else 72.dp).fillMaxHeight()
            // Android also assigns focus here while the new page is still loading.
            .onFocusChanged { if (it.hasFocus && fromContent()) expand() }
            .onPreviewKeyEvent {
                when {
                    it.type != KeyEventType.KeyDown -> false
                    it.key == Key.DirectionRight -> { leave(); true }
                    it.key == Key.DirectionDown || it.key == Key.DirectionUp -> { expand(); false }
                    else -> false
                }
            }
    } else Modifier.fillMaxWidth().heightIn(max = size.height * .60f)
    Column(rail.testTag("sidebar").background(colors.surface).focusGroup().padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (tv) NavigationButton(toggle, "Screenroom", null, false, expanded, Modifier.focusRequester(entry)) {
            if (expanded) leave() else expand()
        }
        if (tv || expanded) {
            Column(Modifier.weight(1f, fill = tv).fillMaxWidth().testTag("sidebar-navigation").verticalScroll(scroll).padding(5.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (tv) Destination.entries.forEach { target ->
                    NavigationButton(target.title, target.title, target.icon, current == target, expanded) { select(target) }
                }
                if (expanded) {
                    if (tv) Box(Modifier.fillMaxWidth().height(1.dp).background(colors.line))
                    LocalCore.current.libraries.forEachIndexed { index, item ->
                        NavigationButton(item.title, item.title, null,
                            current == Destination.LIBRARIES && item.id == library, true,
                            if (!tv && index == 0) Modifier.focusRequester(menuFocus) else Modifier,
                            library = true) { openLibrary(item.id) }
                    }
                    NavigationButton("Refresh", "Refresh", Symbol.REFRESH, false, true,
                        if (!tv && LocalCore.current.libraries.isEmpty()) Modifier.focusRequester(menuFocus) else Modifier, click = refresh)
                    if (status.isNotEmpty()) Label(status, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                }
            }
        }
        if (!tv) Row(Modifier.fillMaxWidth().testTag("sidebar-links"), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Destination.entries.forEach { target ->
                val libraries = target == Destination.LIBRARIES
                NavigationButton(if (libraries) toggle else target.title, target.title, target.icon,
                    if (expanded) libraries else current == target, true, Modifier.weight(1f), bottom = true) {
                    if (!libraries) select(target) else if (expanded) leave() else expand()
                }
            }
        }
    }
}

@Composable
private fun NavigationButton(
    label: String, title: String, icon: Symbol?, active: Boolean, expanded: Boolean,
    modifier: Modifier = Modifier, bottom: Boolean = false, library: Boolean = false, click: () -> Unit
) {
    val colors = LocalScreenroomColors.current
    var focused by remember { mutableStateOf(false) }
    val tint = if (active) colors.accent else colors.secondary
    val show = keyboardNavigation() && focused
    val base = modifier.onFocusChanged { focused = it.isFocused }.focusRing(show)
        .clip(RoundedCornerShape(10.dp)).background(if (active || show) colors.raised else Color.Transparent)
        .semantics {
            contentDescription = label
            if (icon != null || library) selected = active
        }.clickable(role = Role.Button, onClick = click)
    val style = BodyStyle.copy(color = if (active || show) colors.text else colors.secondary,
        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal)
    if (bottom) {
        Column(base.heightIn(min = 56.dp).padding(vertical = 4.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Glyph(requireNotNull(icon), tint)
            BasicText(title, if (label == title) Modifier.clearAndSetSemantics {} else Modifier,
                maxLines = 1, autoSize = TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = 13.sp),
                style = style.copy(fontSize = 13.sp, lineHeight = 17.sp, textAlign = TextAlign.Center))
        }
    } else {
        Row(base.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = if (expanded) 10.dp else 0.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = if (expanded) Arrangement.spacedBy(10.dp) else Arrangement.Center) {
            if (icon != null) Glyph(icon, tint) else if (!library) Slate()
            if (expanded) {
                BasicText(title, Modifier.weight(1f).clearAndSetSemantics {}, style = style)
                if (library) Glyph(Symbol.RIGHT, tint, Modifier.size(18.dp))
            }
        }
    }
}
