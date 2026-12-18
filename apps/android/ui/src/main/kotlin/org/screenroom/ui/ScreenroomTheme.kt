package org.screenroom.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp

internal data class ScreenroomColors(
    val background: Color = Color(0xFF101113),
    val surface: Color = Color(0xFF18191D),
    val raised: Color = Color(0xFF22242A),
    val line: Color = Color(0xFF34363C),
    val text: Color = Color(0xFFF8F7F4),
    val secondary: Color = Color(0xFFB5B7C1),
    val accent: Color = Color(0xFFFF795B),
    val cream: Color = Color(0xFFFFF5DF),
)

internal val LocalScreenroomColors = staticCompositionLocalOf { ScreenroomColors() }
internal val LocalTelevision = staticCompositionLocalOf { false }
internal val BodyStyle = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 16.sp, lineHeight = 24.sp)

@Composable
fun ScreenroomTheme(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalScreenroomColors provides ScreenroomColors(), content = content)
}
