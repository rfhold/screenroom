package org.screenroom.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.runtime.remember

internal enum class PlayerSymbol(val path: String) {
    BACK(Symbol.BACK.path), PLAY(""), PAUSE("M8 4V20M16 4V20"),
    REWIND("M10 4A9 9 0 1 1 3 13M10 1L7 4L10 7"),
    FORWARD("M14 4A9 9 0 1 0 21 13M14 1L17 4L14 7"),
    VOLUME("M2 9H6L12 4V20L6 15H2ZM16 8Q20 12 16 16M19 5Q26 12 19 19"),
    MUTED("M2 9H6L12 4V20L6 15H2ZM16 9L22 15M16 15L22 9"),
    TRACKS("M2 4H22V20H2ZM6 11H10M14 11H18M6 15H18"),
    SETTINGS(Symbol.FILTER.path),
    FULLSCREEN("M3 9V4H9M15 4H21V9M3 15V20H9M15 20H21V15"),
    EXIT_FULLSCREEN("M3 9H9V4M15 4V9H21M3 15H9V20M15 20V15H21"),
    SEARCH(Symbol.SEARCH.path), ERROR("M4 4L20 20M4 20L20 4")
}

private val digits = listOf(
    listOf(14,17,19,21,25,17,14), listOf(4,12,4,4,4,4,14),
    listOf(14,17,1,2,4,8,31), listOf(30,1,1,14,1,1,30),
    listOf(2,6,10,18,31,2,2), listOf(31,16,30,1,1,17,14),
    listOf(6,8,16,30,17,17,14), listOf(31,1,2,4,8,8,8),
    listOf(14,17,17,14,17,17,14), listOf(14,17,17,15,1,2,12),
)

private class Matrix(val canvas: DrawScope, val color: Color, val pitch: Float) {
    fun dot(x: Int, y: Int, radius: Float = .405f) {
        with(canvas) { drawCircle(color, pitch * radius, Offset((x + .5f) * pitch, (y + .5f) * pitch)) }
    }
    fun digit(number: Int, left: Int, top: Int) {
        digits[number].forEachIndexed { y, row ->
            for (x in 0..4) if (row and (16 shr x) != 0) dot(left + x, top + y)
        }
    }
}

@Composable
internal fun ElapsedDigits(time: String, television: Boolean) {
    val height = if (television) 19.dp else 14.dp
    val width = time.fold(-1) { total, c -> total + if (c == ':') 3 else 6 }
    val warm = LocalScreenroomColors.current.cream
    Canvas(Modifier.size(height * (width / 7f), height).semantics { contentDescription = time }) {
        with(Matrix(this, warm, minOf(size.height / 7, size.width / width))) {
            var start = 0
            time.forEach { c ->
                if (c == ':') {
                    dot(start, 2); dot(start, 5)
                    start += 3
                } else {
                    digit(c.digitToInt(), start, 0)
                    start += 6
                }
            }
        }
    }
}

@Composable
internal fun DotIcon(symbol: PlayerSymbol, modifier: Modifier, tint: Color = LocalScreenroomColors.current.cream) {
    val colors = LocalScreenroomColors.current
    val path = remember(symbol) { PathParser().parsePathString(symbol.path).toPath() }
    val ten = remember {
        PathParser().parsePathString("M7.5 11L9.5 9.5V16.5M12.5 11.5A2 2 0 0 1 16.5 11.5V14.5A2 2 0 0 1 12.5 14.5Z").toPath()
    }
    Canvas(modifier) {
        withTransform({ scale(size.width / 24, size.height / 24, Offset.Zero) }) {
            if (symbol == PlayerSymbol.PLAY) {
                repeat(5) { i -> repeat(5 - i) { j ->
                    drawCircle(if (i == 4) colors.orange else tint, 1.53f,
                        Offset(12 + (i - 2) * 4.1f, 12 + (j - 2 + i / 2f) * 4.1f))
                } }
            } else {
                drawPath(path, if (symbol == PlayerSymbol.ERROR) colors.error else tint,
                    style = Stroke(if (symbol == PlayerSymbol.PAUSE) 4f else 2f, cap = StrokeCap.Round, join = StrokeJoin.Round))
                if (symbol == PlayerSymbol.REWIND || symbol == PlayerSymbol.FORWARD)
                    drawPath(ten, tint, style = Stroke(1.5f, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
    }
}
