package org.screenroom.ui

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlin.math.roundToInt

internal data class ScreenroomColors(
    val background: Color = Color.Black,
    val surface: Color = Color(0xFF09090B),
    val raised: Color = Color(0xFF111114),
    val line: Color = Color(0xFF1C1D20),
    val text: Color = Color(0xFFC4C7CD),
    val bright: Color = Color(0xFFF1F3F7),
    val secondary: Color = Color(0xFF959AA2),
    val accent: Color = Color(0xFFB3C7E6),
    val cream: Color = Color(0xFFFAF5EB),
    val error: Color = Color(0xFFFF7A69),
)

internal val LocalScreenroomColors = staticCompositionLocalOf { ScreenroomColors() }
internal val LocalTelevision = staticCompositionLocalOf { false }
internal val BodyStyle = TextStyle(fontFamily = FontFamily.SansSerif, fontSize = 16.sp, lineHeight = 24.sp)

@Composable
fun ScreenroomTheme(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalScreenroomColors provides ScreenroomColors(), content = content)
}

@Composable
internal fun SelectionDot(modifier: Modifier = Modifier) {
    androidx.compose.foundation.layout.Spacer(modifier.size(8.dp).background(LocalScreenroomColors.current.cream, CircleShape))
}

@Composable
internal fun Modifier.dotControl(
    focused: Boolean, shape: Shape = RoundedCornerShape(14.dp),
    outlined: Boolean = false, plated: Boolean = false, primary: Boolean = false,
): Modifier {
    val colors = LocalScreenroomColors.current
    val outline = when {
        focused && outlined -> colors.cream.copy(alpha = .85f)
        primary -> colors.cream.copy(alpha = .35f)
        plated -> colors.line
        else -> Color.Transparent
    }
    val base = clip(shape).border(1.dp, outline, shape)
    if (!focused) return if (plated) base.background(colors.surface) else base
    return base.drawWithCache {
        val pitch = 6.dp.toPx()
        val extent = minOf(size.width, 280.dp.toPx())
        val path = Path()
        var x = pitch / 2
        while (x < extent) {
            var y = pitch / 2
            while (y < size.height) {
                path.addOval(Rect(Offset(x, y), pitch / 6))
                y += pitch
            }
            x += pitch
        }
        val fade = Brush.horizontalGradient(listOf(colors.cream.copy(alpha = .46f), colors.cream.copy(alpha = 0f)), endX = extent)
        onDrawBehind {
            drawRect(colors.raised)
            drawPath(path, fade)
        }
    }
}

internal fun litDots(count: Int, fraction: Float): Int = when {
    count <= 0 || !fraction.isFinite() || fraction <= 0f -> 0
    fraction >= 1f -> count
    else -> maxOf(1, minOf(count - 1, (count * fraction).roundToInt()))
}

@Composable
internal fun DotLevel(fraction: Float, modifier: Modifier = Modifier) {
    val colors = LocalScreenroomColors.current
    Canvas(modifier.fillMaxWidth().height(5.dp)) {
        val pitch = 5.dp.toPx()
        val count = (size.width / pitch).toInt()
        val lit = litDots(count, fraction)
        repeat(count) { i ->
            drawCircle(if (i < lit) colors.accent else colors.secondary.copy(alpha = .5f),
                pitch * if (i < lit) .36f else .28f, Offset((i + .5f) * pitch, size.height / 2))
        }
    }
}

@Composable
internal fun DotActivity() {
    val color = LocalScreenroomColors.current.accent
    val sweeping = rememberInfiniteTransition(label = "Loading").animateFloat(
        0f, 8f, infiniteRepeatable(tween(1400), RepeatMode.Reverse), label = "Lit dot"
    )
    Canvas(Modifier.size(63.dp, 6.dp)) {
        val pitch = size.width / 9
        repeat(9) { index ->
            val alpha = (1f - abs(sweeping.value - index) * .2f).coerceAtLeast(.25f)
            drawCircle(color.copy(alpha = alpha), 2.dp.toPx(), Offset((index + .5f) * pitch, size.height / 2))
        }
    }
}
