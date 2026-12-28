@file:OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)

package org.screenroom.ui

import kotlinx.coroutines.*
import kotlinx.coroutines.test.*
import org.junit.Assert.*
import org.junit.Test
import org.screenroom.core.WatchPlan
import org.screenroom.core.WatchResult

class EpisodeJourneyTest {
    @Test fun watchedDotsDoNotInferCompletionFromProgress() {
        assertEquals(0, watchDots(false, null))
        assertEquals(0, watchDots(false, 0))
        assertEquals(1, watchDots(false, 1))
        assertEquals(2, watchDots(false, 100))
        assertEquals(3, watchDots(true, null))
    }

    @Test fun categoryNavigationUsesCatalogTypes() {
        assertEquals(listOf("Home", "Search", "Movies", "Shows", "Collections", "Libraries", "Settings"),
            Destination.entries.map { it.title })
        assertEquals(listOf("Movie", "Series", "Collection"), Destination.entries.mapNotNull { it.kind })
    }

    @Test fun hintsArePresentationOnlyAndSessionWins() {
        assertEquals(TimelineDisplay("12:30", "50:00", .25f), timelineDisplay(null, null, 25, 3000u))
        assertEquals("25%", timelineDisplay(null, null, 25, null).elapsed)
        assertEquals("–:––", timelineDisplay(null, null, null, null).elapsed)
        assertEquals(TimelineDisplay("0:01", "0:10", .1f), timelineDisplay(1000, 10000, 25, 3000u))
    }

    @Test fun countdownCanBeInterruptedOrSupersededAndNeverStartsTwice() = runTest {
        var starts = 0
        for (mode in listOf("cancel", "stale", "manual", "auto")) {
            val countdown = Autoplay()
            var current = true
            launch { countdown.countdown({ current }) { starts++ } }
            advanceTimeBy(9999)
            assertEquals(1, countdown.remaining)
            when (mode) {
                "cancel" -> countdown.cancel()
                "stale" -> current = false
                "manual" -> countdown.start({ current }) { starts++ }
            }
            advanceTimeBy(1); runCurrent()
            countdown.start({ current }) { starts++ }
            assertEquals(when (mode) { "manual" -> 1; "auto" -> 2; else -> 0 }, starts)
        }
    }

    @Test fun bulkRequiresExactPlanThenReportsPartialAndRefreshes() = runTest {
        val action = WatchAction()
        var plans = 0
        val writes = mutableListOf<String>()
        var refreshed = 0
        suspend fun apply(confirmed: WatchPlan? = null) = action.run(false, true, confirmed,
            plan = { plans++; WatchPlan(27u, "plan$plans") },
            write = { writes += it; WatchResult(25u, 2u) }, refresh = { refreshed++ })
        apply()
        val old = requireNotNull(action.pending)
        assertEquals(27u, old.count)
        action.cancel()
        apply(old)
        apply()
        apply(old)
        assertTrue(writes.isEmpty())
        apply(action.pending)
        assertEquals(listOf("plan2"), writes)
        assertEquals(1, refreshed)
        assertTrue(action.message.contains("25"))
        assertTrue(action.message.contains("2 failed"))
        assertTrue(action.failed)
        assertNull(action.saved)
    }

    @Test fun singlePlanAndWriteFailClosedOnMissingSupportOrCancelledOwner() = runTest {
        val action = WatchAction()
        var writes = 0
        var refreshed = 0
        suspend fun attempt(read: suspend () -> WatchPlan) = action.run(true, false, null, read,
            write = { writes++; WatchResult(1u, 0u) }, refresh = { refreshed++ })
        attempt { error("unsupported") }
        assertTrue(action.failed)
        assertNull(action.saved)
        val job = launch { attempt { withContext(NonCancellable) { delay(200); WatchPlan(1u, "old") } } }
        runCurrent()
        job.cancelAndJoin()
        assertEquals(0, writes)
        attempt { WatchPlan(1u, "current") }
        assertEquals(1, writes)
        assertEquals(1, refreshed)
        assertFalse(action.failed)
        assertEquals(true, action.saved)
    }

    @Test fun cancelledPlanCannotPublishOrWriteAndAnUnconfirmedWriteRefreshesOnce() = runTest {
        val action = WatchAction()
        var refreshed = 0
        var writes = 0
        suspend fun change() = action.run(true, false, null,
            plan = { delay(100); WatchPlan(1u, "plan") },
            write = { writes++; throw PageTraversalTimeout() }, refresh = { refreshed++ })
        val job = launch { change() }
        runCurrent()
        action.cancel()
        job.join()
        assertFalse(action.busy)
        assertNull(action.pending)
        assertEquals(0, writes)
        change()
        assertEquals(1, writes)
        assertEquals(1, refreshed)
        assertTrue(action.message.contains("Could not confirm"))
    }
}
