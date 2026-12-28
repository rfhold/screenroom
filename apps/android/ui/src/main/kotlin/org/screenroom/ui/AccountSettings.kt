package org.screenroom.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import org.screenroom.core.*

@Composable
internal fun AccountCard(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().background(LocalScreenroomColors.current.surface, RoundedCornerShape(10.dp)).padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp), content = content)
}

@Composable
internal fun AccountSettings(session: AccountSession, tab: String) {
    val view = session.view
    val me = view.me ?: return
    val manages = me.admin || me.manager
    val assigned = me.householdId.isNotEmpty()
    Row(Modifier.fillMaxWidth(), verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { Heading(tab, small = true) }
        Action("Refresh account", enabled = !session.busy, icon = Symbol.REFRESH, visible = "", quiet = true) {
            session.manage(accountAction("view"))
        }
    }
    if (session.busy) DotActivity()
    if (session.notice.isNotEmpty()) Label(session.notice, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    when (tab) {
        "Profile" -> {
            AccountCard {
                Heading(me.name, small = true)
                if (me.admin) Label("Server administrator")
                if (assigned) Label("${view.household} · ${if (me.manager) "Manager" else "Member"}")
                NameEditor(session, me)
                ApproveDevice(session)
                ConfirmAction("Sign out", !session.busy, "Sign out of ${me.name} on this device?") { session.logout() }
            }
            val server = LocalServer.current
            AccountCard {
                SettingsRow(server.origin, Symbol.SERVER)
                if (server.manage != null) {
                    ConfirmAction("Manage servers", !session.busy, "Sign out of ${server.origin} to choose or remove a server?") {
                        session.logout(manageServers = true)
                    }
                }
            }
        }
        "Household" -> {
            AccountCard {
                if (assigned) {
                    Heading(view.household, small = true)
                    Label(if (view.sharedHistory) "Using household history and profile" else "Using personal history and profile")
                    Action("Use household history", checked = view.sharedHistory, enabled = !session.busy) {
                        session.manage(accountAction("history", enabled = !view.sharedHistory))
                    }
                    ConfirmAction("Leave household", !session.busy, "Leave ${view.household} and stop access to its shared history?") {
                        session.manage(accountAction("move", me.id))
                    }
                }
                if (!assigned || manages) {
                    EditName(if (assigned) "Rename household" else "Create household", "Household name",
                        view.household, Symbol.HOME, !session.busy) { name ->
                        session.manage(accountAction(if (assigned) "rename" else "create", value = name.trim()))
                    }
                }
                if (manages) {
                    SettingsRow(if (assigned) "Invite to household" else "Invite to server", Symbol.PROFILE, enabled = !session.busy) {
                        session.manage(accountAction("invite"))
                    }
                    if (session.invitation.isNotEmpty()) {
                        SettingsDialog("Invitation", { session.invitation = "" }) {
                            Label("Share this code once. It expires in 24 hours.", muted = true)
                            SelectionContainer { Label(session.invitation) }
                            Action("Hide invitation") { session.invitation = "" }
                        }
                    }
                }
            }
            view.members.forEach { member -> key(member.id) { Member(session, member, false) } }
        }
        "Administration" -> if (me.admin) view.users.forEach { user -> key(user.id) { Member(session, user, true) } }
        "Devices" -> {
            ApproveDevice(session)
            DeviceList(session)
        }
        "Playback" -> {
            AccountCard {
                Heading("In use", small = true)
                view.effective?.let {
                    Label("Audio: ${it.audio.ifBlank { "automatic" }} · Subtitles: ${it.subtitles.ifBlank { "automatic" }}")
                    Label("Autoplay: ${it.autoplay.ifBlank { "on" }} · Bitrate: ${if (it.bitrateKbps == 0u) "automatic" else "${it.bitrateKbps} kbps"}")
                }
                Label("Device preferences take priority over personal preferences, then household preferences.", muted = true)
            }
            AccountCard {
                Defaults(session, "device", view.deviceDefaults)
                Defaults(session, "user", view.userDefaults)
                if (assigned && manages) Defaults(session, "household", view.householdDefaults)
            }
        }
    }
}

@Composable
private fun Defaults(session: AccountSession, target: String, current: PlaybackDefaults?) {
    val (label, icon) = when (target) {
        "device" -> "This device" to Symbol.SERVER
        "user" -> "Personal preferences" to Symbol.PROFILE
        else -> "Household preferences" to Symbol.HOME
    }
    EditAction(label, icon, !session.busy) { close ->
        var audio by remember(current) { mutableStateOf(current?.audio.orEmpty()) }
        var subs by remember(current) { mutableStateOf(current?.subtitles.orEmpty()) }
        var auto by remember(current) { mutableStateOf(current?.autoplay.orEmpty()) }
        var bitrate by remember(current) { mutableStateOf(current?.bitrateKbps?.takeIf { it != 0u }?.toString().orEmpty()) }
        Label("Leave a field blank to inherit its value.", muted = true)
        AccountField("Audio language · en, fr, auto", audio) { audio = it }
        AccountField("Subtitles · language, auto, off", subs) { subs = it }
        AccountField("Maximum bitrate (kbps)", bitrate) { bitrate = it }
        Label("Autoplay next episode")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("", "on", "off").forEach { option ->
                Action(option.ifEmpty { "inherit" }.replaceFirstChar { it.uppercase() }, selected = auto == option,
                    focusKey = "$target:$option") { auto = option }
            }
        }
        val limit = bitrate.trim().ifEmpty { "0" }.toUIntOrNull()
        if (limit == null) Label("Use a whole number of kilobits per second.")
        DialogButtons("Save", !session.busy && limit != null, close) {
            session.manage(accountAction("defaults", target, settings = PlaybackDefaults(audio.trim(), subs.trim(), auto, limit ?: 0u)))
        }
    }
}

@Composable
private fun ApproveDevice(session: AccountSession) {
    EditAction("Enter a device code", Symbol.SERVER, !session.busy) { close ->
        var code by remember { mutableStateOf("") }
        Label("Only enter a code from a device you trust. Approval grants access to your account.")
        AccountField("Device code", code) { code = it }
        DialogButtons("Approve", !session.busy && code.isNotBlank(), close) { session.approve(code) }
    }
}

@Composable
private fun EditName(title: String, label: String, current: String, icon: Symbol, enabled: Boolean,
    focusKey: String = title, save: (String) -> Unit) {
    EditAction(title, icon, enabled, focusKey) { close ->
        var name by remember(current) { mutableStateOf(current) }
        AccountField(label, name) { name = it }
        DialogButtons("Save", enabled && name.isNotBlank() && name.trim() != current, close) { save(name.trim()) }
    }
}

@Composable
private fun NameEditor(session: AccountSession, user: AccountMember) {
    EditName("Edit name", "Display name", user.name, Symbol.PROFILE, !session.busy, "name:${user.id}") {
        session.manage(accountAction("name", user.id, it))
    }
}

@Composable
private fun Member(session: AccountSession, user: AccountMember, admin: Boolean) {
    val view = session.view
    val me = view.me ?: return
    val own = me.id == user.id
    val assigned = user.householdId.isNotBlank()
    val allowed = admin || me.admin || me.manager && !user.admin
    AccountCard {
        val description = listOfNotNull(user.name, "You".takeIf { own }, "Administrator".takeIf { user.admin },
            "Manager".takeIf { user.manager }, "Disabled".takeUnless { user.enabled },
            view.households.firstOrNull { it.id == user.householdId }?.displayName).joinToString(" · ")
        if (!admin && !(assigned && allowed)) {
            Label(description, Modifier.readingFocus("member:${user.id}"))
            return@AccountCard
        }
        var expanded by remember { mutableStateOf(false) }
        SettingsRow(description, if (expanded) Symbol.UP else Symbol.DOWN, focusKey = "member:${user.id}",
            value = if (expanded) "Close" else "Manage") { expanded = !expanded }
        if (!expanded) return@AccountCard
        if (admin) {
            NameEditor(session, user)
            ConfirmAction(if (user.admin) "Remove administrator role" else "Make administrator", !session.busy, user.name) {
                session.manage(accountAction("admin", user.id, enabled = !user.admin))
            }
            if (!own) ConfirmAction(if (user.enabled) "Disable account" else "Enable account", !session.busy, user.name) {
                session.manage(accountAction("enabled", user.id, enabled = !user.enabled))
            }
            val choices = view.households.filter { it.id != user.householdId }
            if (choices.isNotEmpty()) EditAction("Move to household", Symbol.HOME, !session.busy, "move:${user.id}") { close ->
                var target by remember { mutableStateOf("") }
                Label("Choose a household for ${user.name}.")
                choices.forEach { home ->
                    Action(home.displayName, selected = target == home.id) { target = home.id }
                }
                DialogButtons("Move", !session.busy && choices.any { it.id == target }, close) {
                    session.manage(accountAction("move", user.id, target))
                }
            }
        }
        if (assigned && allowed) {
            ConfirmAction(if (user.manager) "Remove manager role" else "Make manager", !session.busy, user.name) {
                session.manage(accountAction("manager", user.id, enabled = !user.manager))
            }
            if (!own && (me.admin || !user.manager)) ConfirmAction("Remove from household", !session.busy, user.name) {
                session.manage(accountAction("move", user.id))
            }
        }
    }
}

@Composable
internal fun AssignProfile(session: AccountSession, source: String, profile: JellyfinProfile?) {
    val others = session.view.users.filter { it.id != session.view.me?.id }
    if (others.isEmpty()) return
    EditAction("Manage another user’s profile", Symbol.PROFILE, !session.busy, "assign:$source") { close ->
        var target by remember { mutableStateOf("") }
        var unlink by remember { mutableStateOf(false) }
        others.forEach { user ->
            Action(user.name, selected = user.id == target, focusKey = "assign:${user.id}") { target = user.id }
        }
        val user = others.firstOrNull { it.id == target }
        if (user != null) {
            if (profile != null) {
                Action("Link ${profile.displayName}", selected = !unlink) { unlink = false }
                Action("Unlink profile", selected = unlink) { unlink = true }
            }
            val next = profile?.takeUnless { unlink }
            Label(if (next == null) "Unlink ${user.name} from this server?" else "Link ${next.displayName} to ${user.name}?")
            DialogButtons("Confirm", !session.busy, close) {
                session.manage(accountAction("profile", user.id, source, profile = next?.id.orEmpty()))
            }
        } else Action("Cancel", click = close)
    }
}
