package org.screenroom.ui

import androidx.compose.foundation.background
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
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import org.screenroom.core.WatchPlan
import org.screenroom.core.WatchResult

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
        try {
            planning = currentCoroutineContext()[Job]
            val target = confirm ?: plan()
            currentCoroutineContext().ensureActive()
            planning = null
            if (target.count == 0u) {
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
            message = if (result.failed > 0u) "Jellyfin updated ${result.updated}. ${result.failed} failed. Check progress before retrying."
                else "Updated ${result.updated} in Jellyfin."
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            message = if (writing) "Could not confirm the change in Jellyfin. Check progress before retrying."
                else "Could not check watch status. Check your Jellyfin profile and server support, then retry."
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
    val jobs = rememberCoroutineScope()
    val bulk = item.kind == "Series" || item.kind == "Season"
    fun change(mark: Boolean, confirm: WatchPlan? = null) {
        jobs.launch {
            state.run(mark, bulk, confirm,
                plan = { coreRequest { store.client.watchPlan(item.id, scope) } },
                write = { token -> coreRequest { store.client.setWatched(item.id, scope, mark, token) } },
                refresh = refresh)
        }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (mark in listOf(true, false)) {
            val label = if (mark) "Mark watched" else "Mark unwatched"
            Action(label, focusKey = "${item.id}:$label") { change(mark) }
        }
    }
    if (state.message.isNotEmpty()) Label(state.message, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, size = 14)
    val pending = state.pending
    if (state.busy || pending != null) Dialog(onDismissRequest = { state.cancel() }) {
        Column(Modifier.background(LocalScreenroomColors.current.raised, RoundedCornerShape(14.dp))
            .verticalScroll(rememberScrollState()).padding(24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            val cancel = remember { FocusRequester() }
            if (!state.writing && keyboardNavigation()) LaunchedEffect(pending) { cancel.requestFocus() }
            if (pending == null) {
                DotActivity()
                Label(if (state.writing) "Updating Jellyfin…" else "Checking with Jellyfin…",
                    Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                if (!state.writing) Action("Cancel", Modifier.focusRequester(cancel), click = state::cancel)
            } else {
                Heading("Sync to Jellyfin", small = true)
                val status = if (state.watched) "watched" else "unwatched"
                val noun = if (pending.count == 1u) "episode" else "episodes"
                Label("Mark ${pending.count} $noun in ${item.title} $status? This may reset playback progress.")
                Action("Cancel", Modifier.focusRequester(cancel), click = state::cancel)
                Action("Mark $status", primary = true) { change(state.watched, pending) }
            }
        }
    }
}
