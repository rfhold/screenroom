package org.screenroom.ui

import androidx.compose.animation.core.LinearEasing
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
import kotlin.math.roundToInt

internal data class ScreenroomColors(
    val background: Color = Color(0xFF050608),
    val sidebar: Color = Color(0xFF090A0D),
    val surface: Color = Color(0xFF111216),
    val raised: Color = Color(0xFF1D1E23),
    val line: Color = Color(0xFF34353C),
    val text: Color = Color(0xFFE2E2E6),
    val orange: Color = Color(0xFFFF795B),
    val bright: Color = Color(0xFFFAF5EB),
    val secondary: Color = Color(0xFFB9BBC5),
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
    focused: Boolean, shape: Shape = RoundedCornerShape(7.dp),
    outlined: Boolean = false, plated: Boolean = false, primary: Boolean = false,
): Modifier {
    val colors = LocalScreenroomColors.current
    val outline = when {
        focused -> if (primary) colors.orange else colors.cream
        plated && outlined -> colors.line
        else -> Color.Transparent
    }
    val base = clip(shape).border(if (focused) 2.dp else 1.dp, outline, shape)
    val plate = if (primary) colors.cream else colors.raised
    if (!focused && !plated) return base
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
        val ink = if (primary) colors.background else colors.cream
        val fade = Brush.horizontalGradient(listOf(ink.copy(alpha = if (focused) .36f else .13f), ink.copy(alpha = .025f)), endX = extent)
        onDrawBehind {
            drawRect(if (plated) plate else colors.raised.copy(alpha = .76f))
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
internal fun DotActivity() = DotField(Modifier.size(112.dp, 14.dp), animated = true)

@Composable
internal fun LoadingPosters() = DotField(Modifier.fillMaxWidth().height(174.dp), animated = true, posters = true)

@Composable
internal fun DotField(modifier: Modifier, animated: Boolean, posters: Boolean = false) {
    val sweeping = if (animated && android.animation.ValueAnimator.areAnimatorsEnabled()) {
        rememberInfiniteTransition(label = "Loading").animateFloat(
            -.25f, 1.25f, infiniteRepeatable(tween(1400, easing = LinearEasing)), label = "Glint"
        )
    } else null
    val dim = Color(0xFF495567)
    val colors = listOf(dim, Color(0xFFC8DCFF), dim)
    androidx.compose.foundation.layout.Spacer(modifier.drawWithCache {
        val pitch = 7.dp.toPx()
        val cols = (size.width / pitch).toInt()
        val rows = (size.height / pitch).toInt()
        val dots = Path()
        for (x in 0 until cols) {
            if (posters && x % 19 >= 16) continue
            for (y in 0 until rows) {
                val center = Offset(size.width / 2 + (x + .5f - cols / 2f) * pitch,
                    size.height / 2 + (y + .5f - rows / 2f) * pitch)
                dots.addOval(Rect(center, pitch * .3f))
            }
        }
        onDrawBehind {
            if (!animated) drawPath(dots, dim.copy(alpha = .45f))
            else {
                val span = (size.width + .35f * size.height).coerceAtLeast(1f)
                val center = span * (sweeping?.value ?: .5f)
                val end = span * .21f
                drawPath(dots, Brush.linearGradient(colors, Offset(center - end, -end * .35f),
                    Offset(center + end, end * .35f)))
            }
        }
    })
}

@Composable
internal fun DotMeter(fraction: Float, volume: Boolean = false) {
    val colors = LocalScreenroomColors.current
    Canvas(Modifier.fillMaxWidth().height(14.dp)) {
        val pitch = 7.dp.toPx()
        val columns = (size.width / pitch).toInt()
        val lit = litDots(columns, fraction)
        repeat(columns) { column ->
            val color = when {
                column >= lit -> Color.White.copy(alpha = .33f)
                volume -> colors.accent
                else -> colors.cream
            }
            val x = size.width / 2 + (column + .5f - columns / 2f) * pitch
            repeat(2) { drawCircle(color, pitch * .33f, Offset(x, (it + .5f) * pitch)) }
        }
    }
}
