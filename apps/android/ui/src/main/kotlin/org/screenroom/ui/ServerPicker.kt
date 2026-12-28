package org.screenroom.ui

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import org.screenroom.core.Client
import org.screenroom.core.ClientConfig

internal data class CurrentServer(val origin: String, val login: LoginLease?, val manage: ((String) -> Unit)?)
internal val LocalServer = staticCompositionLocalOf<CurrentServer> { error("Select a server first") }

internal fun signInClient(origin: String) = createClientOrNull { Client(ClientConfig(origin, "", 15_000u)) }

private fun acceptsOrigin(origin: String): Boolean {
    val probe = signInClient(origin) ?: return false
    probe.close()
    return true
}

@Composable
internal fun ServerGate(endpoint: String?, namespace: String, debug: Boolean, registerBack: (() -> Boolean) -> Unit,
    content: @Composable (String) -> Unit) {
    if (endpoint != null) {
        val origin = remember(endpoint, debug) { serverOrigin(endpoint, debug, allowBare = false) }
        if (origin == null) {
            SideEffect { registerBack { false } }
            SessionPanel { Heading("Invalid server address", small = true) }
        } else CompositionLocalProvider(LocalServer provides CurrentServer(origin, null, null)) { content(origin) }
        return
    }
    val context = LocalContext.current
    val preferences = remember(context, namespace, debug) {
        val disk by lazy { context.getSharedPreferences("screenroom-servers-v1-${namespaceDigest(namespace)}", Context.MODE_PRIVATE) }
        ServerPreferences(debug, { disk.getString("servers", "").orEmpty() },
            { disk.edit().putString("servers", it).commit() })
    }
    var servers by remember { mutableStateOf<Servers?>(null) }
    var error by remember { mutableStateOf("") }
    var managing by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(preferences, attempt) {
        error = ""
        try {
            val (loaded, invalid) = withContext(Dispatchers.IO) { preferences.load() }
            if (invalid) {
                managing = true
                error = "Some saved addresses were invalid. Check the list before you connect."
            }
            servers = loaded
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { error = "Could not load saved servers." }
    }
    val current = servers
    val active = current?.selected
    val login = remember(active, namespace) {
        if (namespace == "default" && active != null) LoginLease(DeviceLogin(context.applicationContext, active)) else null
    }
    if (login?.current == false) {
        SideEffect { registerBack { false } }
        SessionPanel { Label("The account changed in another window. Reopen Screenroom.") }
        return
    }
    if (active != null && !managing) {
        val server = remember(active) { CurrentServer(active, login) { reason -> error = reason; managing = true } }
        CompositionLocalProvider(LocalServer provides server) { content(active) }
        return
    }
    fun dismiss() {
        if (!saving && active != null) { managing = false; error = "" }
    }
    SideEffect { registerBack { if (saving || active != null) { dismiss(); true } else false } }
    if (current == null) {
        SessionPanel {
            if (error.isEmpty()) DotActivity() else {
                Label(error)
                Action("Retry") { attempt++ }
            }
        }
        return
    }
    fun save(next: Servers?, connect: Boolean) {
        if (saving) return
        if (next == null) {
            error = "Enter a host or HTTPS address with an optional port. Omit credentials, paths, queries and fragments."
            return
        }
        saving = true
        error = ""
        scope.launch {
            try {
                if (next.selected != active && login?.replace(null) == false) {
                    error = "Could not remove the saved sign-in. Check storage and try again."
                    return@launch
                }
                withContext(Dispatchers.IO) { preferences.save(next, if (connect) ::acceptsOrigin else null) }
                servers = next
                managing = !connect
            } catch (e: CancellationException) { throw e }
            catch (_: IllegalArgumentException) { error = "Screenroom could not use this server address. Check the hostname and port." }
            catch (_: Exception) { error = "Could not save the server list. Check storage and try again." }
            finally { saving = false }
        }
    }
    val fields: @Composable ColumnScope.() -> Unit = {
        var address by remember { mutableStateOf("") }
        val entry = remember { FocusRequester() }
        if (active == null && keyboardNavigation()) LaunchedEffect(entry) { entry.requestFocus() }
        if (error.isNotEmpty()) Label(error, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        AccountField("Server address", address, modifier = Modifier.focusRequester(entry)) { address = it }
        Label("Enter a hostname or IP address. HTTPS is the default.", muted = true, size = 14)
        Action("Connect", icon = Symbol.SERVER, primary = true, enabled = !saving && address.isNotBlank()) {
            save(current.choose(address, debug), true)
        }
        if (saving) DotActivity()
        if (current.saved.isNotEmpty()) Heading("Saved servers", small = true)
        current.saved.forEach { origin -> key(origin) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                SettingsRow(origin, Symbol.SERVER, Modifier.weight(1f), chosen = origin == active, enabled = !saving) {
                    save(current.choose(origin, debug), true)
                }
                RemoveServer(origin, !saving) { save(current.remove(origin), false) }
            }
        } }
        if (active != null) Action("Cancel", enabled = !saving, quiet = true, click = ::dismiss)
    }
    if (active == null) {
        SessionPanel {
            Heading("Choose a server", small = true)
            fields()
        }
    } else {
        Box(Modifier.fillMaxSize().background(LocalScreenroomColors.current.background))
        SettingsDialog("Screenroom servers", ::dismiss, fields)
    }
}

@Composable
private fun RemoveServer(origin: String, enabled: Boolean, remove: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Action("Remove $origin", visible = "", icon = Symbol.CLOSE, enabled = enabled) { open = true }
    if (open) SettingsDialog("Remove server", { open = false }) {
        Label("Remove $origin from this device? Your account and preferences stay intact.")
        DialogButtons("Remove", enabled, { open = false }, remove)
    }
}
