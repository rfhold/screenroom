@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package org.screenroom.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.*
import org.screenroom.core.DeviceAction
import org.screenroom.core.DeviceInfo
import org.screenroom.core.DeviceView

private fun deviceAction(operation: String, target: String = "", state: String = "", item: String = "",
    session: String = "", position: UInt = 0u, message: String = "") =
    DeviceAction(operation, target, "", item, "", state, position, 0u, message, session)

internal fun remotePosition(position: Long, duration: UInt) =
    position.coerceIn(0L, duration.takeIf { it > 0u }?.toLong() ?: UInt.MAX_VALUE.toLong()).toUInt()

@Composable
internal fun DevicePulse(playback: NativePlayback?, item: Title?, receive: suspend (DeviceAction) -> Unit) {
    val account = LocalAccount.current
    val client = LocalCore.current.client
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val handler by rememberUpdatedState(receive)
    val revision = account.revision
    val name = (if (LocalTelevision.current) "Android TV" else "Android") + " · " + android.os.Build.MODEL
    LaunchedEffect(lifecycle, client, playback) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var ticks = 0
            while (isActive) {
                try {
                    if (ticks++ % 3 == 0) account.reload()
                    if (revision != account.revision) break
                    val session = playback?.session?.sessionId
                    val request = if (playback != null && playback.active && !session.isNullOrBlank() && item != null) {
                        val duration = remotePosition(playback.duration ?: 0L, 0u)
                        DeviceAction("pulse", "", name, item.id, item.title, if (playback.paused) "paused" else "playing",
                            remotePosition(playback.position, duration), duration, "", session)
                    } else deviceAction("pulse", state = "idle").copy(name = name)
                    val command = coreRequest { client.connect(request) }.command
                    if (revision != account.revision) break
                    if (command != null && command.target == account.view.deviceId) handler(command)
                } catch (e: CancellationException) { currentCoroutineContext().ensureActive() }
                catch (e: Exception) {
                    if (account.expired(e)) break
                    account.notice = "Could not update device activity."
                }
                delay(5000)
            }
        }
    }
}

@Composable
internal fun SendToDevice(item: Title) {
    val session = LocalAccount.current
    var open by remember(item.id) { mutableStateOf(false) }
    Action("Play on another device", visible = "", icon = Symbol.SERVER) { open = true }
    if (open) Dialog(onDismissRequest = { open = false }) {
        Column(Modifier.background(LocalScreenroomColors.current.background).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Heading("Play on another device", small = true)
            Label(item.title)
            DeviceList(session, item)
            Action("Close") { open = false }
        }
    }
}

@Composable
internal fun DeviceList(session: AccountSession, item: Title? = null) {
    val client = LocalCore.current.client
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var view by remember { mutableStateOf<DeviceView?>(null) }
    var status by remember { mutableStateOf("") }
    var failed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var revision by remember { mutableIntStateOf(0) }
    LaunchedEffect(lifecycle, revision, busy) {
        if (busy) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (isActive) {
                try {
                    view = coreRequest { client.connect(deviceAction("list")) }
                    failed = false
                } catch (e: CancellationException) { currentCoroutineContext().ensureActive(); failed = true }
                catch (e: Exception) { if (session.expired(e)) break; failed = true }
                delay(5000)
            }
        }
    }
    fun send(action: DeviceAction) {
        if (busy) return
        status = ""
        busy = true
        scope.launch {
            try {
                coreRequest { client.connect(action) }
                status = if (action.operation in setOf("share", "allow", "revoke")) "Device updated." else "Command sent."
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { if (!session.expired(e)) status = "Command unconfirmed. Check device activity before retrying." }
            finally { busy = false }
        }
    }
    if (status.isNotBlank()) Label(status)
    if (busy || view == null && !failed) DotActivity()
    if (failed) {
        Label("Could not refresh devices.")
        Action("Retry") { revision++ }
        return
    }
    val devices = view?.devices?.filter { item == null || it.id != session.view.deviceId && it.canControl } ?: return
    if (devices.isEmpty()) Label("No available devices. Open Screenroom on the other device.", muted = true)
    devices.forEach { device -> key(device.id) {
        val here = device.id == session.view.deviceId
        val name = "${device.name} · ${device.userName}" + if (here) " · This device" else ""
        if (item != null) Action(name, enabled = !busy, focusKey = device.id) {
            send(deviceAction("play", device.id, item = item.id))
        } else AccountCard {
            Label(name)
            Label(if (device.sessionId.isBlank()) "Idle" else "${device.state} · ${device.activity()}", muted = true)
            if (device.userId == session.view.me?.id) {
                if (session.view.me?.householdId?.isNotBlank() == true) {
                    Action("Shared device", checked = device.shared, enabled = !busy, focusKey = "share:${device.id}") {
                        send(deviceAction("share", device.id, if (device.shared) "off" else "on"))
                    }
                    Action("Allow household control", checked = device.allowControl, enabled = !busy, focusKey = "allow:${device.id}") {
                        send(deviceAction("allow", device.id, if (device.allowControl) "off" else "on"))
                    }
                }
                if (!here) ConfirmAction("Sign out device", !busy) { send(deviceAction("revoke", device.id)) }
            }
            if (!here && device.sessionId.isNotEmpty()) key(device.sessionId) {
                if (device.canControl) {
                    val paused = device.state == "paused"
                    Action(if (paused) "Resume" else "Pause", enabled = !busy, focusKey = "pause:${device.id}") {
                        send(deviceAction(if (paused) "resume" else "pause", device.id, session = device.sessionId))
                    }
                    listOf(-10, 10).forEach { delta ->
                        Action(if (delta > 0) "Forward 10 seconds" else "Back 10 seconds", enabled = !busy, focusKey = "$delta:${device.id}") {
                            send(deviceAction("seek", device.id, session = device.sessionId,
                                position = remotePosition(device.positionMs.toLong() + delta * 1000, device.durationMs)))
                        }
                    }
                }
                if (device.canStop) {
                    var message by remember { mutableStateOf("") }
                    AccountField("Stop message", message) { message = it.take(300) }
                    Action("Stop playback", enabled = !busy, focusKey = "stop:${device.id}") {
                        send(deviceAction("stop", device.id, session = device.sessionId, message = message.trim()))
                    }
                }
            }
        }
    } }
    if (item == null) {
        Heading("Recent activity", small = true)
        if (view?.history.isNullOrEmpty()) Label("No recent playback.", muted = true)
        view?.history?.forEach { event ->
            Label("${event.userName} · ${event.name}\n${event.activity()}\n${event.updated}",
                Modifier.readingFocus("event:${event.sessionId}").padding(8.dp))
        }
    }
}

private fun DeviceInfo.activity() = "$title · ${positionMs / 1000u}s" +
    if (durationMs > 0u) " / ${durationMs / 1000u}s" else ""
