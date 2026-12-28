package org.screenroom.ui

import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

internal suspend fun <A, B> readTogether(
    primary: suspend () -> A,
    secondary: suspend () -> B,
    onPrimary: (A) -> Unit = {},
): Pair<A, B> = coroutineScope {
    val other = async { secondary() }
    val first = primary()
    currentCoroutineContext().ensureActive()
    onPrimary(first)
    first to other.await()
}
