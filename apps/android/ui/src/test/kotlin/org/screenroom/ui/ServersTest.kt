package org.screenroom.ui

import org.junit.Assert.*
import org.junit.Test

class ServersTest {
    @Test fun invalidIdnCannotBeAddedRestoredOrUsedAsAnOverride() {
        val invalid = "https://xn--a.example"
        assertNull(Servers().choose(invalid, false))
        assertNull(serverOrigin(invalid, true, allowBare = false))
        assertEquals(Servers(), Servers.decode("$invalid\n$invalid", false))
        assertEquals("https://xn--bcher-kva.example", serverOrigin("xn--bcher-kva.example", false))
    }

    @Test fun equivalentIpv6LiteralsShareOneOriginAndSelection() {
        val first = requireNotNull(Servers().choose("[2001:0DB8:0:0000:0:0:0:1]:8443", false))
        val same = requireNotNull(first.choose("https://[2001:db8::1]:8443/", false))
        assertEquals(listOf("https://[2001:db8::1]:8443"), same.saved)
        assertEquals(first, same)
        assertEquals("https://[::]", serverOrigin("[0:0:0:0:0:0:0:0]", false))
        assertEquals("https://[1::2:0:0:3:4]", serverOrigin("[1:0:0:2:0:0:3:4]", false))
        assertEquals("https://[::ffff:c000:201]", serverOrigin("[::ffff:192.0.2.1]", false))
        assertNull(serverOrigin("[fe80::1%25eth0]", false))
        assertNull(serverOrigin("[::1::2]", false))
    }

    @Test fun failedCoreValidationLeavesDiskUntouchedAndConstructionPreservesCancellation() {
        val previous = requireNotNull(Servers().choose("old.test", false))
        val disk = ServerPreferences(false, { previous.encode(false) }, { error("must not write") })
        val next = requireNotNull(previous.choose("new.test", false))
        assertThrows(IllegalArgumentException::class.java) {
            disk.save(next) { origin ->
                assertEquals("https://new.test", origin)
                createClientOrNull<String> { error("rejected by core") } != null
            }
        }
        assertEquals(previous, disk.load().first)
        assertNull(createClientOrNull<String> { throw IllegalArgumentException("invalid session") })
        assertThrows(java.util.concurrent.CancellationException::class.java) {
            createClientOrNull<String> { throw java.util.concurrent.CancellationException() }
        }
    }

    @Test fun launchOnlyAcceptsOverridesInDebugAndInvalidOnesDoNotFallThrough() {
        assertEquals(LaunchOptions(), launchOptions(false) { error("Release must ignore extras") })
        assertNull(launchOptions(true) { null }.endpoint)
        assertEquals("", launchOptions(true) { "" }.endpoint)
        assertNull(serverOrigin("", true, allowBare = false))
        assertNull(serverOrigin("local.test", true, allowBare = false))
        assertEquals("http://localhost:3000", serverOrigin("http://LOCALHOST:3000/", true, allowBare = false))
    }

    @Test fun normalizeBareHostsAndDefaultPorts() {
        listOf(" Example.TEST/ ", "https://EXAMPLE.test:443", "HTTPS://example.test/").forEach {
            assertEquals("https://example.test", serverOrigin(it, false))
        }
        assertEquals("https://192.168.0.1:8080", serverOrigin("192.168.0.1:8080", false))
        assertEquals("https://[::1]:8443", serverOrigin("[::1]:8443", false))
        assertEquals("https://server", serverOrigin("server", false))
        assertEquals("http://127.0.0.1", serverOrigin("http://127.0.0.1:80/", true))
    }

    @Test fun rejectSecretsPathsBadPortsAndAmbiguousHosts() {
        listOf("", "https://", "name:secret@host", "https://user@server", "//server", "http://server",
            "server//", "server/path", "server?#", "server?secret", "server#token", "ftp://server",
            "server:", "server:0", "server:+1", "server:65536", "server:abc", "server:1:2",
            "a_b", "server\\other", "127.1", "127.000.0.1", "0x7f000001", "2130706433", "256.0.0.1",
            "http://localhost.example.test", "http://localhost.", "http://[::1]").forEach {
            assertNull(it, serverOrigin(it, true))
        }
        assertNull(serverOrigin("http://localhost", false))
    }

    @Test fun onlyExplicitSelectionSurvivesRestartAndRemovalNeverFailsOver() {
        var raw = ""
        val disk = ServerPreferences(false, { raw }, { raw = it; true })
        assertEquals(Servers() to false, disk.load())
        val first = requireNotNull(Servers().choose("one", false))
        val second = requireNotNull(first.choose("two", false))
        val again = requireNotNull(second.choose("https://ONE:443/", false))
        assertEquals(listOf("https://one", "https://two"), again.saved)
        disk.save(again)
        assertEquals(again to false, disk.load())
        assertEquals(first, again.remove("https://two"))
        disk.save(again.remove("https://one"))
        assertNull(disk.load().first.selected)
        disk.save(disk.load().first.remove("https://two"))
        assertEquals(Servers() to false, disk.load())
    }

    @Test fun reloadDropsUnsafeEntriesAndOrphanSelections() {
        val raw = "http://localhost\nhttp://localhost\nhttps://secret@bad\nhttps://safe"
        assertEquals(Servers(listOf("https://safe")) to true, ServerPreferences(false, { raw }, { false }).load())
        assertNull(Servers.decode("https://missing\nhttps://safe", false).selected)
        assertThrows(IllegalArgumentException::class.java) { Servers(listOf("https://user@bad")).encode(false) }
    }

    @Test fun failedCommitRestoresThePreviousInMemorySelection() {
        var raw = "https://one\nhttps://one"
        val disk = ServerPreferences(false, { raw }, { raw = it; false })
        assertThrows(IllegalStateException::class.java) { disk.save(Servers()) }
        assertEquals("https://one", disk.load().first.selected)
    }

    @Test fun preferencesIsolateOriginsNamespacesUsersAndOverrides() {
        fun key(origin: String, prefix: String = "default", id: String = "id", qa: Boolean = false) =
            accountSettingsNamespace(prefix, origin, id, false, qa)
        val a = "https://an.test"
        val b = "https://c0.test"
        assertEquals(a.hashCode(), b.hashCode())
        assertEquals(5, setOf(key(a), key(b), key(a, "test"), key(a, id = "other"), key(a, qa = true)).size)
    }
}
