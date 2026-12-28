package org.screenroom.ui

import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog

@Composable
internal fun SuccessToast(message: String, clear: () -> Unit) {
    val context = LocalContext.current
    LaunchedEffect(message) {
        if (message.isNotEmpty()) {
            Toast.makeText(context, message, Toast.LENGTH_SHORT).show()
            clear()
        }
    }
}

@Composable
internal fun SettingsDialog(title: String, dismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismissRequest = dismiss) {
        DialogFocusScope {
            val first = remember { FocusRequester() }
            if (keyboardNavigation()) LaunchedEffect(first) { first.requestFocus() }
            Column(Modifier.widthIn(max = 460.dp).fillMaxWidth().imePadding()
                .background(LocalScreenroomColors.current.raised, RoundedCornerShape(16.dp))
                .semantics { paneTitle = title }.focusRequester(first).focusGroup()
                .verticalScroll(rememberScrollState()).padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Heading(title, small = true)
                content()
            }
        }
    }
}

@Composable
internal fun EditAction(label: String, icon: Symbol, enabled: Boolean, focusKey: String = label,
    content: @Composable ColumnScope.(close: () -> Unit) -> Unit) {
    var open by remember(focusKey) { mutableStateOf(false) }
    var restore by remember(focusKey) { mutableStateOf(false) }
    val trigger = remember { FocusRequester() }
    val keyboard = keyboardNavigation()
    SettingsRow(label, icon, Modifier.focusRequester(trigger), enabled = enabled, focusKey = focusKey) { open = true }
    LaunchedEffect(restore, enabled) {
        if (restore && enabled) {
            if (keyboard) trigger.requestFocus()
            restore = false
        }
    }
    if (open) {
        fun close() {
            open = false
            restore = keyboard
        }
        SettingsDialog(label, ::close) { content(::close) }
    }
}

@Composable
internal fun DialogButtons(save: String, enabled: Boolean, close: () -> Unit, submit: () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Action("Cancel", quiet = true, click = close)
        Action(save, enabled = enabled, primary = true, icon = Symbol.CHECK) {
            close()
            submit()
        }
    }
}

@Composable
internal fun ConfirmAction(label: String, enabled: Boolean, detail: String = "Confirm this change?", submit: () -> Unit) {
    EditAction(label, Symbol.WARNING, enabled) { close ->
        Label(detail)
        DialogButtons("Confirm", enabled, close, submit)
    }
}
