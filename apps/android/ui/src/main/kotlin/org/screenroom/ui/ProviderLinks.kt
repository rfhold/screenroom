package org.screenroom.ui

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun ProviderLinks(item: Title, initial: Boolean) {
    val record = item.record
    val rating = ratingPresentation(record.rating, record.metadataRetrievedAt)
    val links = record.providerReferences.mapNotNull { ref ->
        val presentation = ref.presentation(record.rating, rating.score)
        presentation.url?.let { ref.provider to it }
    }.distinct()
    val handler = LocalUriHandler.current
    val tv = LocalTelevision.current
    var scan by remember(item.id) { mutableStateOf<Pair<String, String>?>(null) }
    if (links.isNotEmpty()) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        links.forEachIndexed { index, (provider, url) ->
            val name = when (provider.lowercase()) {
                "tmdb" -> "TMDB"
                "imdb" -> "IMDb"
                else -> provider
            }
            var focused by remember { mutableStateOf(false) }
            Row(Modifier.returnableFocus("provider:$url", initial = initial && index == 0)
                .onFocusChanged { focused = it.isFocused }
                .dotControl(focused && keyboardNavigation(), outlined = true)
                .semantics { contentDescription = "Open $name" }
                .clickable(role = Role.Button) {
                    if (tv) scan = name to url
                    else try { handler.openUri(url) } catch (_: Exception) { scan = name to url }
                }.heightIn(min = 48.dp).padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                when (name) {
                    "TMDB" -> Image(painterResource(R.drawable.tmdb), null, Modifier.size(68.dp, 12.dp))
                    "IMDb" -> Image(painterResource(R.drawable.imdb), null, Modifier.size(44.dp, 23.dp))
                    else -> Label(name)
                }
                Label("↗", Modifier.clearAndSetSemantics {}, muted = true, size = 14)
            }
        }
    }
    if (record.rating != null || record.providerReferences.isNotEmpty()) {
        val metadata = buildList {
            if (record.rating != null) add(rating.disclosure)
            for (ref in record.providerReferences) {
                val status = providerStatus(ref.status)
                if (links.none { it.first == ref.provider }) add("${ref.provider} · ${status ?: "No link"}")
                else if (status != null) add("${ref.provider} · $status")
            }
            if (record.metadataRetrievedAt.isNotBlank()) add(metadataDate(record.metadataRetrievedAt))
        }
        if (metadata.isNotEmpty()) Label(metadata.joinToString("  "), muted = true, size = 13)
    }
    scan?.let { (name, url) -> ScanLink(name, url) { scan = null } }
}

@Composable
private fun ScanLink(name: String, url: String, dismiss: () -> Unit) {
    val matrix by produceState<com.google.zxing.common.BitMatrix?>(null, url) {
        value = withContext(Dispatchers.Default) {
            runCatching { QRCodeWriter().encode(url, BarcodeFormat.QR_CODE, 1, 1) }.getOrNull()
        }
    }
    Dialog(onDismissRequest = dismiss) {
        Column(Modifier.background(LocalScreenroomColors.current.raised, RoundedCornerShape(16.dp))
            .verticalScroll(rememberScrollState()).padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Heading("Open on $name", small = true)
            matrix?.let { code ->
                Canvas(Modifier.size(196.dp).background(Color.White).semantics { contentDescription = "Scan with your phone" }) {
                    val pitch = (size.minDimension / code.width).toInt().toFloat()
                    val margin = (size.minDimension - pitch * code.width).toInt() / 2
                    for (y in 0 until code.height) for (x in 0 until code.width) {
                        if (code[x, y]) drawRect(Color.Black, Offset(margin + x * pitch, margin + y * pitch), Size(pitch, pitch))
                    }
                }
            }
            Label(url, size = 14)
            val close = remember { FocusRequester() }
            LaunchedEffect(close) { close.requestFocus() }
            var focused by remember { mutableStateOf(false) }
            Box(Modifier.focusRequester(close).onFocusChanged { focused = it.isFocused }
                .dotControl(focused && keyboardNavigation(), outlined = true, plated = true)
                .clickable(role = Role.Button, onClick = dismiss).heightIn(min = 48.dp).padding(horizontal = 18.dp),
                contentAlignment = Alignment.Center) { Label("Close") }
        }
    }
}
