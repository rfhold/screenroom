package org.screenroom.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.ui.Alignment
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.Job
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import org.screenroom.core.WatchPlan
import org.screenroom.core.WatchResult

internal val LocalWatchJobs = staticCompositionLocalOf<CoroutineScope> { error("No watch scope") }

internal fun watchChoices(watched: Boolean?) = if (watched == null) listOf(true, false) else listOf(!watched)

internal class WatchAction {
    var busy by mutableStateOf(false)
        private set
    var pending by mutableStateOf<WatchPlan?>(null)
        private set
    var watched by mutableStateOf(false)
        private set
    var writing by mutableStateOf(false)
        private set
    private var planning: Job? = null
    var message by mutableStateOf("")
        private set
    var saved by mutableStateOf<Boolean?>(null)
        private set
    var failed by mutableStateOf(false)
        private set

    fun cancel() {
        planning?.cancel()
        pending = null
    }
    suspend fun run(mark: Boolean, bulk: Boolean, confirm: WatchPlan?, plan: suspend () -> WatchPlan,
        write: suspend (String) -> WatchResult, refresh: () -> Unit) {
        if (busy || confirm !== pending || confirm != null && watched != mark) return
        watched = mark
        pending = null
        busy = true
        message = ""
        failed = false
        try {
            planning = currentCoroutineContext()[Job]
            val target = confirm ?: plan()
            currentCoroutineContext().ensureActive()
            planning = null
            if (target.count == 0u) {
                failed = true
                message = "No matching titles to update."
                return
            }
            if (confirm == null && (bulk || target.count > 1u)) {
                pending = target
                return
            }
            writing = true
            val result = write(target.token)
            currentCoroutineContext().ensureActive()
            failed = result.failed > 0u || result.updated != target.count
            saved = mark.takeUnless { failed }
            message = when {
                result.failed > 0u -> "${result.updated} saved · ${result.failed} failed"
                failed -> "Saved ${result.updated} of ${target.count}. Check progress."
                else -> "Saved"
            }
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            failed = true
            if (writing) saved = null
            message = if (writing) "Could not confirm. Check progress."
                else "Could not check watch status."
        } finally {
            planning = null
            val submitted = writing
            writing = false
            busy = false
            currentCoroutineContext().ensureActive()
            if (submitted) refresh()
        }
    }
}

@Composable
internal fun WatchActions(item: Title, library: String, state: WatchAction, refresh: () -> Unit) {
    if (item.kind !in setOf("Series", "Season", "Episode", "Movie")) return
    val store = LocalCore.current
    val scope = store.requestScope(library)
    val jobs = LocalWatchJobs.current
    DisposableEffect(state) { onDispose { state.cancel() } }
    val bulk = item.kind == "Series" || item.kind == "Season"
    fun change(mark: Boolean, confirm: WatchPlan? = null) {
        jobs.launch {
            state.run(mark, bulk, confirm,
                plan = { coreRequest { store.client.watchPlan(item.id, scope) } },
                write = { token -> coreRequest { store.client.setWatched(item.id, scope, mark, token) } },
                refresh = refresh)
        }
    }
    val choices = watchChoices(state.saved ?: item.watched)
    val mark = choices.singleOrNull()
    var choosing by remember(state, mark) { mutableStateOf(false) }
    val label = when (mark) {
        true -> "Mark watched"
        false -> "Mark unwatched"
        null -> "Set watch status"
    }
    val colors = LocalScreenroomColors.current
    var focused by remember { mutableStateOf(false) }
    var showResult by remember(state.message) { mutableStateOf(state.message.isNotEmpty()) }
    LaunchedEffect(state.message) {
        if (showResult && !state.failed) {
            kotlinx.coroutines.delay(2000)
            showResult = false
        }
    }
    Box(Modifier.returnableFocus("watch:${item.id}").onFocusChanged { focused = it.isFocused }
        .dotControl(keyboardNavigation() && focused, outlined = true, plated = true)
        .semantics {
            contentDescription = label
            liveRegion = LiveRegionMode.Polite
            if (state.busy) { disabled(); stateDescription = "Saving" }
            else if (showResult) stateDescription = state.message
        }.clickable(role = Role.Button) {
            if (!state.busy) {
                if (mark == null) choosing = true else change(mark)
            }
        }
        .size(if (LocalTelevision.current) 51.dp else 48.dp), contentAlignment = Alignment.Center) {
        when {
            state.busy -> CircularProgressIndicator(Modifier.size(22.dp), color = colors.cream, strokeWidth = 2.dp)
            showResult && state.failed -> Glyph(Symbol.WARNING, colors.error)
            showResult -> Glyph(Symbol.CHECK, colors.cream)
            else -> Glyph(if (mark == false) Symbol.UNWATCH else Symbol.WATCH, colors.cream)
        }
    }
    if (state.failed) BasicText(state.message, Modifier.widthIn(max = 142.dp).clearAndSetSemantics {},
        style = BodyStyle.copy(color = colors.error, fontSize = 13.sp, lineHeight = 17.sp))
    if (choosing) Dialog(onDismissRequest = { choosing = false }) {
        Column(Modifier.background(colors.raised, RoundedCornerShape(14.dp))
            .verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Heading("Set watch status", small = true)
            Label(item.title)
            choices.forEach { choice ->
                Action(if (choice) "Mark watched" else "Mark unwatched") {
                    choosing = false
                    change(choice)
                }
            }
            Action("Cancel") { choosing = false }
        }
    }
    val pending = state.pending
    if (pending != null) Dialog(onDismissRequest = { state.cancel() }) {
        Column(Modifier.background(LocalScreenroomColors.current.raised, RoundedCornerShape(14.dp))
            .verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            val cancel = remember { FocusRequester() }
            if (!state.writing && keyboardNavigation()) LaunchedEffect(pending) { cancel.requestFocus() }
            val status = if (state.watched) "watched" else "unwatched"
            val noun = if (pending.count == 1u) "episode" else "episodes"
            Heading("Mark ${pending.count} $noun $status?", small = true)
            Label("${item.title} · This may reset playback progress.")
            Action("Cancel", Modifier.focusRequester(cancel), click = state::cancel)
            Action("Mark $status", primary = true) { change(state.watched, pending) }
        }
    }
}
