package org.screenroom.ui

import kotlinx.coroutines.test.runTest
import org.junit.Assert.*
import org.junit.Test
import javax.crypto.AEADBadTagException
import javax.crypto.KeyGenerator

class RememberedLoginTest {
    private class MemoryStorage : LoginStorage {
        var login: Login? = null
        var unavailable = false
        override fun load() = login
        override fun save(login: Login) { check(!unavailable); this.login = login }
        override fun clear() { check(!unavailable); login = null }
    }

    @Test fun credentialsAreAuthenticatedForOneOrigin() {
        val key = KeyGenerator.getInstance("AES").generateKey()
        val login = Login("user", "fake-session-token")
        val origin = "https://one.invalid"
        val bytes = sealLogin(key, origin, login)
        assertFalse(bytes.decodeToString().contains(login.token))
        assertFalse(bytes.contentEquals(sealLogin(key, origin, login)))
        val loaded = openLogin(key, origin, bytes)
        assertEquals(login.userId, loaded.userId)
        assertEquals(login.token, loaded.token)
        assertThrows(AEADBadTagException::class.java) { openLogin(key, "https://two.invalid", bytes) }
        bytes[0] = bytes[0].inc()
        assertThrows(AEADBadTagException::class.java) { openLogin(key, origin, bytes) }
    }

    @Test fun staleActivityCannotRestoreAfterLogoutOrEraseNextAccount() = runTest {
        val disk = MemoryStorage()
        val first = LoginLease(disk)
        val login = Login("user", "token")
        assertTrue(first.replace(login))
        val next = LoginLease(disk)
        assertSame(login, next.load())
        assertTrue(next.replace(null))
        assertFalse(first.current)
        assertFalse(first.replace(login))
        assertNull(disk.login)
        val other = Login("other", "token2")
        assertTrue(next.replace(other))
        assertFalse(first.replace(null))
        assertSame(other, disk.login)
    }

    @Test fun unavailableStorageReportsFailure() = runTest {
        val disk = MemoryStorage().apply { unavailable = true }
        val lease = LoginLease(disk)
        assertFalse(lease.replace(Login("user", "token")))
        assertNull(disk.login)
        assertFalse(lease.replace(null))
    }
}
