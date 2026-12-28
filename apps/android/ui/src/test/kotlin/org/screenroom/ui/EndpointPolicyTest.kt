package org.screenroom.ui

import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertEquals
import org.junit.Test
import org.screenroom.core.AccountView

class EndpointPolicyTest {
    @Test fun releaseIgnoresAllLaunchOverrides() {
        assertEquals(LaunchOptions(), launchOptions(false) { error("Release must not read extras") })
        val extras = mapOf("SCREENROOM_API_ENDPOINT" to "https://test.example", "SCREENROOM_USER_ID" to "user",
            "SCREENROOM_E2E_SETTINGS_NAMESPACE" to "test")
        assertEquals(LaunchOptions("https://test.example", "test"), launchOptions(true) { key ->
            check(key != "SCREENROOM_USER_ID")
            extras[key]
        })
    }

    @Test fun uncertainSelfChangesRequireFreshSignIn() {
        for (action in listOf("history", "create")) assertEquals(true, changesOwnScope(action, "", "self"))
        assertEquals(true, changesOwnScope("move", "self", "self"))
        assertEquals(false, changesOwnScope("move", "other", "self"))
        assertEquals(false, changesOwnScope("defaults", "user", "self"))
    }

    @Test fun profileRevisionInvalidatesPersonalStateWithoutChangingHistoryMode() {
        val view = AccountView(null, "", emptyList(), emptyList(), "", "device", null, null, null, null,
            "", false, emptyList(), emptyList(), "first")
        assertEquals(false, view.scopeChanged(view.copy(invitation = "new")))
        assertEquals(true, view.scopeChanged(view.copy(profileRevision = "second")))
        assertEquals(true, view.scopeChanged(view.copy(sharedHistory = true)))
    }

    @Test fun remoteSeekSaturatesAtSessionBounds() {
        assertEquals(0u, remotePosition(-2000L, 10000u))
        assertEquals(10000u, remotePosition(14000L, 10000u))
        assertEquals(14000u, remotePosition(14000L, 0u))
        assertEquals(UInt.MAX_VALUE, remotePosition(Long.MAX_VALUE, 0u))
    }

    @Test fun noLaunchOverrideStartsWithoutAnEndpoint() {
        assertNull(launchOptions(true) { null }.endpoint)
        assertNull(launchOptions(false) { error("Release must not read extras") }.endpoint)
        assertEquals("e2e-default", launchOptions(true) { if (it == "SCREENROOM_E2E_SETTINGS_NAMESPACE") "default" else null }.namespace)
    }

    @Test fun debugAllowsOnlyExactLoopbackHttp() {
        listOf("http://127.0.0.1:50051", "http://localhost:50062", "http://LOCALHOST:50062/").forEach { assertNull(endpointError(it, true)) }
        listOf("http://example.com", "http://127.1", "http://2130706433", "http://127.0.0.1.evil.test", "http://localhost.", "http://[::1]").forEach { assertNotNull(it, endpointError(it, true)) }
    }

    @Test fun releaseRequiresExplicitHttps() {
        assertNotNull(endpointError("http://127.0.0.1:50051", false))
        assertNotNull(endpointError("http://localhost", false))
        assertNull(endpointError("https://api.example.test:443", false))
        assertNull(endpointError("https://api.example.test", true))
    }

    @Test fun rejectsAmbiguousOrCredentialedOrigins() {
        listOf("http://localhost@evil.test", "https://name:secret@example.test", "http://evil.test@localhost", "http://localhost%40evil.test", "http://localhost\\@evil.test", "http:///localhost", "//localhost", "http://localhost:0", "http://localhost:65536", "http://localhost:-2", "http://localhost/path", "http://localhost?x=1", "http://localhost#fragment", " http://localhost", "http://local_host", "file:///localhost").forEach { endpoint ->
            assertNotNull(endpoint, endpointError(endpoint, true))
            assertNotNull(endpoint, endpointError(endpoint, false))
        }
    }
}
