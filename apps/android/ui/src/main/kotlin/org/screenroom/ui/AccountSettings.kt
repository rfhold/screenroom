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
    Heading(tab, small = true)
    if (session.busy) DotActivity()
    if (session.notice.isNotEmpty()) Label(session.notice, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    Action("Refresh account", enabled = !session.busy, icon = Symbol.REFRESH) { session.manage(accountAction("view")) }
    when (tab) {
        "Profile" -> {
            AccountCard {
                Heading(me.name, small = true)
                if (me.admin) Label("Server administrator")
                if (assigned) Label("${view.household} · ${if (me.manager) "Manager" else "Member"}")
                NameEditor(session, me)
                Action("Sign out", enabled = !session.busy) { session.logout() }
            }
            AccountCard {
                var code by remember { mutableStateOf("") }
                AccountField("Device approval code", code) { code = it }
                Action("Approve device", enabled = !session.busy && code.isNotBlank()) {
                    session.approve(code)
                    code = ""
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
                    ConfirmAction("Leave household", !session.busy) { session.manage(accountAction("move", me.id)) }
                }
                if (!assigned || manages) {
                    var name by remember(view.household) { mutableStateOf(view.household) }
                    AccountField("Household name", name) { name = it }
                    Action(if (assigned) "Rename household" else "Create household", enabled = !session.busy && name.isNotBlank()) {
                        session.manage(accountAction(if (assigned) "rename" else "create", value = name.trim()))
                    }
                }
                if (manages) {
                    Action(if (assigned) "Invite to household" else "Invite to server", enabled = !session.busy) {
                        session.manage(accountAction("invite"))
                    }
                    if (session.invitation.isNotEmpty()) {
                        Label("Single-use invitation · expires in 24 hours", muted = true)
                        SelectionContainer { Label(session.invitation) }
                        Action("Hide invitation") { session.invitation = "" }
                    }
                }
            }
            view.members.forEach { member -> key(member.id) { Member(session, member, false) } }
        }
        "Administration" -> if (me.admin) view.users.forEach { user -> key(user.id) { Member(session, user, true) } }
        "Devices" -> DeviceList(session)
        "Playback" -> {
            Label("Device settings override your personal settings, then household settings. Leave a field blank to inherit.", muted = true)
            view.effective?.let {
                Label("In use: audio ${it.audio.ifBlank { "automatic" }}, subtitles ${it.subtitles.ifBlank { "automatic" }}, " +
                    "autoplay ${it.autoplay.ifBlank { "on" }}, ${if (it.bitrateKbps == 0u) "automatic bitrate" else "${it.bitrateKbps} kbps"}")
            }
            Defaults(session, "device", view.deviceDefaults)
            Defaults(session, "user", view.userDefaults)
            if (assigned && manages) Defaults(session, "household", view.householdDefaults)
        }
    }
}

@Composable
private fun Defaults(session: AccountSession, target: String, current: PlaybackDefaults?) {
    AccountCard {
        var audio by remember(current) { mutableStateOf(current?.audio.orEmpty()) }
        var subs by remember(current) { mutableStateOf(current?.subtitles.orEmpty()) }
        var auto by remember(current) { mutableStateOf(current?.autoplay.orEmpty()) }
        var bitrate by remember(current) { mutableStateOf(current?.bitrateKbps?.takeIf { it != 0u }?.toString().orEmpty()) }
        Heading(target.replaceFirstChar { it.uppercase() }, small = true)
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
        Action("Save $target settings", enabled = !session.busy && limit != null) {
            session.manage(accountAction("defaults", target, settings = PlaybackDefaults(audio.trim(), subs.trim(), auto, limit ?: 0u)))
        }
    }
}

@Composable
internal fun ConfirmAction(label: String, enabled: Boolean, submit: () -> Unit) {
    var confirming by remember(label) { mutableStateOf(false) }
    Action(if (confirming) "Confirm: $label" else label, enabled = enabled) {
        if (confirming) submit()
        confirming = !confirming
    }
    if (confirming) Action("Cancel") { confirming = false }
}

@Composable
private fun NameEditor(session: AccountSession, user: AccountMember) {
    var name by remember(user.name) { mutableStateOf(user.name) }
    AccountField("Display name", name) { name = it }
    Action("Save name", enabled = !session.busy && name.isNotBlank() && name != user.name, focusKey = "name:${user.id}") {
        session.manage(accountAction("name", user.id, name.trim()))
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
        Label(listOfNotNull(user.name, "You".takeIf { own }, "Administrator".takeIf { user.admin },
            "Manager".takeIf { user.manager }, "Disabled".takeUnless { user.enabled },
            view.households.firstOrNull { it.id == user.householdId }?.displayName).joinToString(" · "))
        if (admin) {
            NameEditor(session, user)
            ConfirmAction(if (user.admin) "Remove administrator role" else "Make administrator", !session.busy) {
                session.manage(accountAction("admin", user.id, enabled = !user.admin))
            }
            if (!own) ConfirmAction(if (user.enabled) "Disable account" else "Enable account", !session.busy) {
                session.manage(accountAction("enabled", user.id, enabled = !user.enabled))
            }
            view.households.filter { it.id != user.householdId }.forEach { home ->
                ConfirmAction("Move to ${home.displayName}", !session.busy) {
                    session.manage(accountAction("move", user.id, home.id))
                }
            }
        }
        if (assigned && allowed) {
            ConfirmAction(if (user.manager) "Remove manager role" else "Make manager", !session.busy) {
                session.manage(accountAction("manager", user.id, enabled = !user.manager))
            }
            if (!own && (me.admin || !user.manager)) ConfirmAction("Remove from household", !session.busy) {
                session.manage(accountAction("move", user.id))
            }
        }
    }
}

@Composable
internal fun AssignProfile(session: AccountSession, source: String, profile: JellyfinProfile?) {
    val others = session.view.users.filter { it.id != session.view.me?.id }
    if (others.isEmpty()) return
    var target by remember(source) { mutableStateOf("") }
    AccountCard {
        Heading("Assign a profile to another user", small = true)
        others.forEach { user ->
            Action(user.name, selected = user.id == target, focusKey = "assign:${user.id}") { target = user.id }
        }
        others.firstOrNull { it.id == target }?.let { user -> key(user.id, profile?.id) {
            if (profile != null) ConfirmAction("Link ${profile.displayName} to ${user.name}", !session.busy) {
                session.manage(accountAction("profile", user.id, source, profile = profile.id))
            }
            ConfirmAction("Unlink ${user.name} from this server", !session.busy) {
                session.manage(accountAction("profile", user.id, source))
            }
        } }
    }
}
