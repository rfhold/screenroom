package org.screenroom.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.screenroom.core.*

internal val LocalAccount = staticCompositionLocalOf<AccountSession> { error("Sign in required") }
internal fun accountAction(operation: String, target: String = "", value: String = "", enabled: Boolean = false,
    settings: PlaybackDefaults? = null, profile: String = "") =
    AccountAction(operation, target, value, enabled, settings, profile)

private fun auth(operation: String, code: String = "", name: String = "", transaction: String = "") =
    SignInAction(operation, name, code, transaction, "")

internal fun changesOwnScope(operation: String, target: String, self: String?) =
    operation == "history" || operation == "create" || operation == "move" && target == self

internal fun AccountView.scopeChanged(next: AccountView) =
    profileRevision != next.profileRevision || sharedHistory != next.sharedHistory ||
        me?.householdId != next.me?.householdId || me?.admin != next.me?.admin || me?.manager != next.me?.manager

internal class AccountSession(private val client: Client, initial: AccountView, private val scope: CoroutineScope,
    private val end: (String) -> Unit, private val signOut: (Boolean) -> Unit) {
    var view by mutableStateOf(initial)
        private set
    var busy by mutableStateOf(false)
        private set
    var notice by mutableStateOf("")
    var success by mutableStateOf("")
    var invitation by mutableStateOf("")
    var revision by mutableIntStateOf(0)
        private set
    private val lock = Mutex()

    fun expired(e: Exception): Boolean {
        if (e !is ClientException.Rpc || e.code != 16u) return false
        end("Session expired. Sign in again.")
        return true
    }

    suspend fun reload(action: AccountAction = accountAction("view")) = lock.withLock {
        val next = coreRequest { client.manage(action) }
        if (next.me == null || next.me?.id != view.me?.id) {
            end("Account changed. Sign in again.")
            return@withLock
        }
        if (view.scopeChanged(next)) {
            revision++
            invitation = ""
        }
        view = next
        if (next.invitation.isNotBlank()) invitation = next.invitation
    }

    private fun submit(action: String, target: String = "", work: suspend () -> Unit) {
        if (busy) return
        val scopeChange = changesOwnScope(action, target, view.me?.id)
        fun uncertainScope() = end("Account change unconfirmed. Sign in again to check your current settings.")
        busy = true
        notice = ""
        scope.launch {
            try {
                work()
                success = when (action) {
                    "approve" -> "Device approved."
                    "view" -> "Account refreshed."
                    else -> "Changes saved."
                }
            } catch (e: CancellationException) {
                if (scopeChange && isActive) uncertainScope()
                throw e
            }
            catch (e: Exception) {
                if (!expired(e)) {
                    if (scopeChange) uncertainScope()
                    else notice = when (action) {
                        "approve" -> "Approval unconfirmed. Check the device and request a new code if needed."
                        "view" -> "Could not refresh your account. Check your connection and retry."
                        else -> "Could not confirm the change. Check current settings before trying again."
                    }
                }
            } finally { busy = false }
        }
    }
    fun manage(action: AccountAction) = submit(action.operation, action.target) { reload(action) }
    fun approve(code: String) = submit("approve") { coreRequest { client.signIn(auth("approve", code.trim())) } }
    fun logout(manageServers: Boolean = false) {
        if (!busy) signOut(manageServers)
    }
}

@Composable
internal fun AccountField(label: String, value: String, secret: Boolean = false, modifier: Modifier = Modifier, change: (String) -> Unit) {
    val colors = LocalScreenroomColors.current
    var focused by remember { mutableStateOf(false) }
    Label(label, muted = true, size = 14)
    BasicTextField(value, change, modifier.fillMaxWidth().heightIn(min = if (LocalTelevision.current) 51.dp else 48.dp)
        .onFocusChanged { focused = it.isFocused }.dotControl(focused, outlined = true, plated = true)
        .padding(12.dp).semantics { contentDescription = label },
        singleLine = true, textStyle = BodyStyle.copy(color = colors.bright), cursorBrush = SolidColor(colors.cream),
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None)
}

@Composable
internal fun SessionGate(endpoint: String, registerBack: (() -> Boolean) -> Unit,
    content: @Composable (String, String) -> Unit) {
    val manage = LocalServer.current.manage
    val login = LocalServer.current.login
    var signed by remember { mutableStateOf<Login?>(null) }
    var restored by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(login != null) }
    var storageFailed by remember { mutableStateOf(false) }
    var removalFailed by remember { mutableStateOf(false) }
    var readAttempt by remember { mutableIntStateOf(0) }
    val gateScope = rememberCoroutineScope()
    fun forget(reason: String, choose: Boolean = false) {
        signed = null
        restored = false
        loading = true
        gateScope.launch(start = CoroutineStart.UNDISPATCHED) {
            storageFailed = login?.replace(null) == false
            removalFailed = storageFailed
            ensureActive()
            message = reason
            loading = false
            if (!storageFailed && choose) manage?.invoke(reason)
        }
    }
    LaunchedEffect(readAttempt) {
        if (login == null) return@LaunchedEffect
        try {
            val saved = login.load()
            ensureActive()
            if (login.current) {
                signed = saved
                restored = saved != null
                storageFailed = false
            }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { storageFailed = true }
        finally { loading = false }
    }
    if (loading || storageFailed) {
        SideEffect { registerBack { false } }
        SessionPanel {
            Label(endpoint, muted = true)
            if (loading) DotActivity() else {
                if (removalFailed) Label("Could not remove your saved sign-in. Check storage and retry removal.")
                else {
                    Label("Could not access your saved sign-in. Retry or remove it from this device.")
                    Action("Retry") { loading = true; readAttempt++ }
                }
                Action("Remove saved sign-in") { forget("") }
                if (manage != null) Action("Remove and choose server") { forget("", true) }
            }
        }
        return
    }
    var retry by remember { mutableIntStateOf(0) }
    val base = remember(endpoint, retry) { signInClient(endpoint) }
    if (base == null) {
        SideEffect { registerBack { false } }
        SessionPanel {
            Label(endpoint, muted = true)
            Label("Could not open this server address.")
            Action("Retry", icon = Symbol.REFRESH) { retry++ }
            if (manage != null) Action("Manage servers", icon = Symbol.SERVER) { forget("", true) }
        }
        return
    }
    DisposableEffect(base) { onDispose { base.cancelAll(); base.close() } }
    val identity = signed
    if (identity != null) {
        val opened = remember(base, identity) {
            try { Result.success(base.withSession(identity.userId, identity.token)) }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { Result.failure<Client>(e) }
        }
        val client = opened.getOrNull()
        if (client == null) {
            if (opened.exceptionOrNull() is ClientException.InvalidArgument) {
                LaunchedEffect(identity) {
                    if (signed === identity) forget("Invalid session. Sign in again.")
                }
            } else {
                SideEffect { registerBack { false } }
                SessionPanel {
                    Label("Could not open your session on $endpoint.")
                    Action("Retry") { retry++ }
                    Action("Remove saved sign-in") { forget("") }
                    if (manage != null) Action("Remove and choose server") { forget("", true) }
                }
            }
            return
        }
        key(identity.userId) {
            DisposableEffect(client) { onDispose { client.cancelAll(); client.close() } }
            val scope = rememberCoroutineScope()
            var account by remember { mutableStateOf<AccountSession?>(null) }
            var failed by remember { mutableStateOf(false) }
            var attempt by remember { mutableIntStateOf(0) }
            var leaving by remember { mutableStateOf(false) }
            fun end(reason: String) { if (signed === identity && !leaving) forget(reason) }
            fun logout(choose: Boolean) {
                if (leaving || signed !== identity) return
                leaving = true
                scope.launch(start = CoroutineStart.UNDISPATCHED) {
                    val removed = login?.replace(null) != false
                    ensureActive()
                    val reason = try {
                        coreRequest { client.signIn(auth("logout")) }
                        ""
                    } catch (_: Exception) {
                        currentCoroutineContext().ensureActive()
                        "Signed out here. Server revocation could not be confirmed."
                    }
                    if (signed === identity) {
                        signed = null
                        restored = false
                        message = reason
                        storageFailed = !removed
                        removalFailed = !removed
                        if (removed && choose) manage?.invoke(reason)
                    }
                }
            }
            if (leaving) {
                SideEffect { registerBack { true } }
                SessionPanel { Label("Signing out of $endpoint…"); DotActivity() }
            } else {
                LaunchedEffect(attempt) {
                    failed = false
                    try {
                        val view = coreRequest { client.manage(accountAction("view")) }
                        if (view.me?.id != identity.userId) {
                            end("Account changed. Sign in again.")
                            return@LaunchedEffect
                        }
                        ensureActive()
                        if (signed !== identity || leaving || login?.current == false) return@LaunchedEffect
                        val saved = restored || login?.replace(identity) != false
                        ensureActive()
                        account = AccountSession(client, view, scope, ::end, ::logout).apply {
                            if (!saved) success = "Could not save your sign-in securely. Sign in again next time."
                        }
                    } catch (e: CancellationException) { currentCoroutineContext().ensureActive(); failed = true }
                    catch (e: Exception) {
                        if (e is ClientException.Rpc && e.code == 16u) end("Session expired. Sign in again.")
                        else failed = true
                    }
                }
                val active = account
                if (active != null) key(active.revision) {
                    SuccessToast(active.success) { active.success = "" }
                    CompositionLocalProvider(LocalAccount provides active) { content(identity.userId, identity.token) }
                } else {
                    SideEffect { registerBack { false } }
                    SessionPanel {
                        Label(endpoint, muted = true)
                        if (!failed) Label("Loading account…") else {
                            Label("Could not load your account.")
                            Action("Retry") { attempt++ }
                            ConfirmAction("Sign out", true, "Sign out of $endpoint?") { logout(false) }
                            if (manage != null) ConfirmAction("Manage servers", true, "Sign out of $endpoint to choose another server?") {
                                logout(true)
                            }
                        }
                    }
                }
            }
        }
        return
    }
    var status by remember { mutableStateOf<SignInResult?>(null) }
    var pair by remember { mutableStateOf<SignInResult?>(null) }
    var busy by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val tv = LocalTelevision.current
    val browser = LocalUriHandler.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    fun openBrowser(result: SignInResult) {
        val link = browserSignInLink(endpoint, result.url, result.code)
        if (link == null) {
            message = "Check the server address before continuing on another device."
            return
        }
        try {
            browser.openUri(link)
            message = ""
        } catch (_: Exception) {
            message = "Couldn’t open a browser. Use the code below on another device."
        }
    }
    fun enter(result: SignInResult) {
        check(result.userId.isNotBlank() && result.token.isNotBlank())
        signed = Login(result.userId, result.token)
        message = ""
    }
    fun send(action: SignInAction, launchBrowser: Boolean = false) {
        if (busy) return
        busy = true
        if (action.operation != "status") message = ""
        scope.launch {
            try {
                val result = coreRequest { base.signIn(action) }
                ensureActive()
                when (action.operation) {
                    "status" -> status = result
                    "pair" -> {
                        pair = result
                        if (launchBrowser && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) openBrowser(result)
                    }
                    else -> enter(result)
                }
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) {
                message = if (action.operation == "status") "Could not reach sign-in services." else "Sign-in failed. Check your information and try again."
            } finally { busy = false }
        }
    }
    SideEffect { registerBack { if (pair != null) { pair = null; message = ""; true } else false } }
    LaunchedEffect(Unit) { send(auth("status")) }
    val pending = pair
    LaunchedEffect(pending, lifecycle) {
        if (pending == null) return@LaunchedEffect
        try {
            val result = withTimeoutOrNull(pending.expiresIn.toLong().coerceIn(0, 300) * 1000) {
                var approved: SignInResult? = null
                lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
                    while (isActive && approved == null) {
                        val poll = coreRequest { base.signIn(auth("poll", transaction = pending.transaction)) }
                        if (poll.token.isNotEmpty() && pair === pending) {
                            approved = poll
                            enter(poll)
                        } else delay(2500)
                    }
                }
                approved
            }
            if (result == null && pair === pending) { pair = null; message = "Code expired. Request a new code." }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) {
            if (pair === pending) { pair = null; message = "Could not confirm approval. Request a new code." }
        }
    }
    SessionPanel {
        val info = status
        if (manage == null) SettingsRow(endpoint, Symbol.SERVER)
        else SettingsRow(endpoint, Symbol.SERVER, value = "Servers", enabled = !busy || info == null) {
            pair = null
            manage("")
        }
        if (message.isNotEmpty()) Label(message)
        when {
            pending != null -> {
                val link = remember(pending) { pairingLink(pending.url, pending.code) }
                if (!tv && browserSignInLink(endpoint, pending.url, pending.code) != null) {
                    Action("Open browser", primary = true) { openBrowser(pending) }
                    Label("Sign in, approve this code, then return to Screenroom.")
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Column(Modifier.widthIn(max = 254.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Heading(pending.code, small = true)
                        Label(if (link != null) "Scan the QR code or open:" else "Open on another device:")
                        Label(link?.substringBefore('#') ?: "$endpoint/signin", size = 14)
                        Label("Choose Enter a device code. Already signed in? Go to Settings → Devices.")
                        Action("Cancel") { message = ""; pair = null }
                    }
                    if (link != null) LocalQrCode(link)
                }
            }
            info == null -> if (!busy) Action("Retry") { message = ""; send(auth("status")) }
            else -> {
                if (info.mode == "local") {
                    Heading("Choose a user", small = true)
                    info.users.forEach { user ->
                        Action(user.displayName, Modifier.testTag("local-user:${user.id}"), enabled = !busy) {
                            send(auth("select", user.id))
                        }
                    }
                    EditAction(if (info.needsAdmin) "Create first administrator" else "Join with an invitation",
                        Symbol.PROFILE, !busy) { close ->
                        var name by remember { mutableStateOf("") }
                        var code by remember { mutableStateOf("") }
                        AccountField("Display name", name) { name = it }
                        AccountField(if (info.needsAdmin) "Administrator claim" else "Invitation code", code, true) { code = it }
                        DialogButtons("Create account", !busy && name.isNotBlank() && code.isNotBlank(), close) {
                            send(auth("register", code.trim(), name.trim()))
                        }
                    }
                } else if (info.needsAdmin) Label("Create the first administrator on the web before pairing.")
                if (!tv && !info.needsAdmin) {
                    Action("Sign in with browser", enabled = !busy, primary = info.mode != "local") {
                        send(auth("pair", name = "Android"), launchBrowser = true)
                    }
                }
                if (!info.needsAdmin) Action("Sign in with device code", enabled = !busy, primary = tv) {
                    send(auth("pair", name = if (tv) "Android TV" else "Android"))
                }
            }
        }
        if (busy) DotActivity()
    }
}

@Composable
internal fun SessionPanel(content: @Composable ColumnScope.() -> Unit) {
    Box(Modifier.fillMaxSize().background(LocalScreenroomColors.current.background).safeDrawingPadding().imePadding(),
        contentAlignment = androidx.compose.ui.Alignment.Center) {
        Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Heading("Screenroom")
            content()
        }
    }
}
