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
import kotlin.math.*

internal enum class PlayerSymbol {
    BACK, PLAY, PAUSE, REWIND, FORWARD, VOLUME, MUTED, TRACKS, SETTINGS, FULLSCREEN, EXIT_FULLSCREEN, SEARCH, ERROR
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
    fun line(x: Int, y: Int, u: Int, v: Int) {
        val steps = maxOf(abs(u - x), abs(v - y), 1)
        for (i in 0..steps) dot(x + (u - x) * i / steps, y + (v - y) * i / steps)
    }
    fun box(x: Int, y: Int, width: Int, height: Int) {
        line(x, y, x + width, y)
        line(x, y, x, y + height)
        line(x + width, y, x + width, y + height)
        line(x, y + height, x + width, y + height)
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
    val coral = LocalScreenroomColors.current.error
    Canvas(modifier) {
        when (symbol) {
            PlayerSymbol.PLAY -> {
                val unit = size.minDimension / 104f
                repeat(5) { i -> repeat(5 - i) { j ->
                    val x = 28 + 20 * i
                    val y = 64 + 14 * (j - 2 + i / 2f)
                    drawCircle(if (i == 4) coral else tint, 6.2f * unit, Offset((x - 12) * unit, (y - 12) * unit))
                } }
            }
            PlayerSymbol.ERROR -> with(Matrix(this, coral, size.minDimension / 9)) {
                line(0, 0, 8, 8); line(8, 0, 0, 8)
            }
            PlayerSymbol.REWIND, PlayerSymbol.FORWARD -> with(Matrix(this, tint, size.minDimension / 19)) {
                val direction = if (symbol == PlayerSymbol.FORWARD) -1 else 1
                for (i in 0..34) {
                    val angle = -1.57 + i * .135
                    dot(9 + direction * (8 * cos(angle)).roundToInt(), 10 + (8 * sin(angle)).roundToInt(), .46f)
                }
                for (i in 1..2) { dot(9 + direction * i, 2 - i); dot(9 + direction * i, 2 + i) }
                digit(3, 4, 7); digit(0, 10, 7)
            }
            else -> with(Matrix(this, tint, size.minDimension / 17)) {
                when (symbol) {
                    PlayerSymbol.PAUSE -> for (x in listOf(3, 4, 5, 11, 12, 13)) line(x, 2, x, 14)
                    PlayerSymbol.BACK -> { line(1, 8, 15, 8); line(1, 8, 7, 2); line(1, 8, 7, 14) }
                    PlayerSymbol.SEARCH -> {
                        for (i in 0..31) dot(6 + (5 * cos(i * PI / 16)).roundToInt(), 6 + (5 * sin(i * PI / 16)).roundToInt())
                        line(10, 10, 15, 15)
                    }
                    PlayerSymbol.TRACKS -> {
                        box(0, 2, 16, 12); line(3, 8, 6, 8); line(9, 8, 13, 8); line(4, 11, 12, 11)
                    }
                    PlayerSymbol.VOLUME, PlayerSymbol.MUTED -> {
                        for (x in 1..8) {
                            val n = maxOf(2, x - 2)
                            line(x, 8 - n, x, 8 + n)
                        }
                        if (symbol == PlayerSymbol.MUTED) {
                            line(11, 6, 15, 10); line(11, 10, 15, 6)
                        } else for (x in listOf(11, 14)) for (y in (9 - x)..(x - 9)) {
                            dot(x + 1 - (y * y / (x - 6f)).roundToInt(), 8 + y)
                        }
                    }
                    PlayerSymbol.SETTINGS -> for (y in listOf(3, 8, 13)) {
                        val x = if (y == 8) 11 else 5
                        line(1, y, x - 3, y); line(x + 3, y, 15, y); box(x - 1, y - 1, 2, 2)
                    }
                    PlayerSymbol.FULLSCREEN, PlayerSymbol.EXIT_FULLSCREEN -> for (x in listOf(1, 15)) for (y in listOf(2, 14)) {
                        val u = if (x < 8) x + 5 else x - 5
                        val v = if (y < 8) y + 5 else y - 5
                        val exit = symbol == PlayerSymbol.EXIT_FULLSCREEN
                        line(x, if (exit) v else y, u, if (exit) v else y)
                        line(if (exit) u else x, y, if (exit) u else x, v)
                    }
                }
            }
        }
    }
}
