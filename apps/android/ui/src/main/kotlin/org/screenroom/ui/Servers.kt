package org.screenroom.ui

import java.util.concurrent.CancellationException

internal fun <T : Any> createClientOrNull(create: () -> T): T? = try {
    create()
} catch (e: CancellationException) {
    throw e
} catch (_: Exception) {
    null
}

internal data class Servers(val saved: List<String> = emptyList(), val selected: String? = null) {
    fun choose(address: String, debug: Boolean): Servers? {
        val origin = serverOrigin(address, debug) ?: return null
        return Servers((saved + origin).distinct(), origin)
    }

    fun remove(origin: String) = Servers(saved - origin, selected?.takeUnless { it == origin })

    fun encode(debug: Boolean): String {
        require(selected == null || selected in saved)
        require(saved.all { serverOrigin(it, debug, allowBare = false) == it })
        return (listOf(selected.orEmpty()) + saved).joinToString("\n")
    }

    companion object {
        fun decode(raw: String, debug: Boolean): Servers {
            val lines = raw.split('\n')
            val saved = lines.drop(1).mapNotNull { serverOrigin(it, debug, allowBare = false) }.distinct()
            val selected = serverOrigin(lines.first(), debug, allowBare = false)?.takeIf { it in saved }
            return Servers(saved, selected)
        }
    }
}

internal class ServerPreferences(
    private val debug: Boolean,
    private val read: () -> String,
    private val write: (String) -> Boolean,
) {
    fun load(): Pair<Servers, Boolean> {
        val raw = read()
        val servers = Servers.decode(raw, debug)
        return servers to (servers.encode(debug) != raw)
    }

    fun save(next: Servers, validateSelection: ((String) -> Boolean)? = null) {
        val previous = read()
        val encoded = next.encode(debug)
        if (validateSelection != null) require(validateSelection(requireNotNull(next.selected)))
        if (!write(encoded)) {
            // SharedPreferences also updates its process cache on failed commits.
            write(previous)
            error("Could not save servers")
        }
    }
}
