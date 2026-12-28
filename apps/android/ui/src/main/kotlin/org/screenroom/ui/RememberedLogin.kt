package org.screenroom.ui

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class Login(val userId: String, val token: String)

internal fun sealLogin(key: SecretKey, origin: String, login: Login): ByteArray {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key)
    cipher.updateAAD(origin.toByteArray())
    check(cipher.iv.size == 12)
    return cipher.iv + cipher.doFinal("${login.userId}\n${login.token}".toByteArray())
}

internal fun openLogin(key: SecretKey, origin: String, bytes: ByteArray): Login {
    require(bytes.size > 28)
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, 12))
    cipher.updateAAD(origin.toByteArray())
    val fields = cipher.doFinal(bytes, 12, bytes.size - 12).decodeToString().split('\n')
    require(fields.size == 2 && fields.none { it.isBlank() })
    return Login(fields[0], fields[1])
}

internal interface LoginStorage {
    fun load(): Login?
    fun save(login: Login)
    fun clear()
}

internal class DeviceLogin(private val context: Context, private val origin: String) : LoginStorage {
    private val file get() = AtomicFile(File(requireNotNull(context.noBackupFilesDir), "login-v1"))
    private val alias = "screenroom-login-v1"
    private fun store() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    private fun key() = store().getKey(alias, null) as SecretKey?

    override fun load(): Login? {
        val source = file
        if (!source.baseFile.exists()) return null
        return openLogin(requireNotNull(key()), origin, source.readFully())
    }

    override fun save(login: Login) {
        val secret = key() ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256).build())
            generateKey()
        }
        val bytes = sealLogin(secret, origin, login)
        val target = file
        val stream = target.startWrite()
        try {
            stream.write(bytes)
            target.finishWrite(stream)
            check(target.readFully().contentEquals(bytes))
        } catch (e: Exception) {
            target.failWrite(stream)
            throw e
        }
    }

    override fun clear() {
        try {
            val target = file
            target.delete()
            check(!target.baseFile.exists())
        } catch (_: Exception) {
            store().deleteEntry(alias)
        }
    }
}

// Serialize activity recreation with logout. An older activity cannot publish or erase a replacement login.
internal class LoginLease(private val storage: LoginStorage) {
    companion object {
        private val lock = Mutex()
        private var generation by mutableStateOf(Any())
    }
    private var owner by mutableStateOf(generation)
    val current get() = owner === generation

    suspend fun load() = withContext(Dispatchers.IO) {
        lock.withLock { if (current) storage.load() else null }
    }

    suspend fun replace(login: Login?): Boolean = withContext(NonCancellable + Dispatchers.IO) {
        lock.withLock {
            if (!current) return@withLock false
            try {
                if (login == null) storage.clear() else storage.save(login)
                true
            } catch (_: Exception) {
                false
            } finally {
                androidx.compose.runtime.snapshots.Snapshot.withMutableSnapshot {
                    owner = Any()
                    generation = owner
                }
            }
        }
    }
}
