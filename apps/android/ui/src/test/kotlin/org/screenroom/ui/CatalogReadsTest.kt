@file:OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)

package org.screenroom.ui

import kotlinx.coroutines.*
import kotlinx.coroutines.test.*
import org.junit.Assert.*
import org.junit.Test

class CatalogReadsTest {
    @Test fun rowsAppearBeforeLibrariesAndTheTotalTracksTheLongerRead() = runTest {
        var published = -1L
        val result = readTogether(
            primary = { delay(150); listOf("progress", "movies") },
            secondary = { delay(500); "libraries" },
            onPrimary = { published = currentTime },
        )
        assertEquals(150L, published)
        assertEquals(500L, currentTime)
        assertEquals(listOf("progress", "movies") to "libraries", result)
    }

    @Test fun creditsOverlapTheItemAndParentChain() = runTest {
        val result = readTogether(
            primary = { delay(100); delay(100); "episode" },
            secondary = { delay(100); delay(150); "credits" },
        )
        assertEquals("episode" to "credits", result)
        assertEquals(250L, currentTime)
    }

    @Test fun lateFailureIsReportedEvenIfRowsAlreadyAppeared() = runTest {
        var published = false
        val failure = runCatching {
            readTogether({ delay(10); "rows" }, { delay(20); error("libraries") }, { published = true })
        }.exceptionOrNull()
        assertTrue(published)
        assertEquals("libraries", failure?.message)
    }

    @Test fun cancelledOwnerCannotPublishAndCancelsBothReads() = runTest {
        var published = false
        var creditsStopped = false
        val work = launch {
            readTogether(
                primary = { withContext(NonCancellable) { delay(20) }; "stale" },
                secondary = { try { awaitCancellation() } finally { creditsStopped = true } },
                onPrimary = { published = true },
            )
        }
        runCurrent()
        work.cancelAndJoin()
        assertTrue(creditsStopped)
        assertFalse(published)
    }
}
