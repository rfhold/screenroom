package org.screenroom.ui

import java.net.IDN
import java.net.URI
import java.security.MessageDigest

internal fun pairingLink(address: String, code: String): String? {
    if (!Regex("[A-F0-9]{4}-[A-F0-9]{4}").matches(code)) return null
    val uri = runCatching { URI(address) }.getOrNull() ?: return null
    if (uri.host.isNullOrBlank() || uri.rawUserInfo != null || uri.rawPath != "/signin" ||
        uri.rawQuery != null || uri.rawFragment != null || uri.rawAuthority.endsWith(":") ||
        uri.port != -1 && uri.port !in 1..65535 || '%' in uri.rawAuthority) return null
    val loopback = uri.host.lowercase() in setOf("localhost", "127.0.0.1", "[::1]")
    if (!uri.scheme.equals("https", true) && !(loopback && uri.scheme.equals("http", true))) return null
    return "$address#pair=$code"
}

internal fun browserSignInLink(endpoint: String, address: String, code: String): String? {
    val origin = serverOrigin(endpoint, debug = true, allowBare = false) ?: return null
    val link = pairingLink(address, code) ?: return null
    return link.takeIf { serverOrigin(address.removeSuffix("/signin"), debug = true, allowBare = false) == origin }
}

data class LaunchOptions(val endpoint: String? = null, val namespace: String = "default")

fun launchOptions(debug: Boolean, extra: (String) -> String?) = if (!debug) LaunchOptions() else LaunchOptions(
    extra("SCREENROOM_API_ENDPOINT"),
    extra("SCREENROOM_E2E_SETTINGS_NAMESPACE")?.let { if (it == "default") "e2e-default" else it } ?: "default",
)

internal fun serverOrigin(input: String, debug: Boolean, allowBare: Boolean = true): String? {
    val address = if (allowBare) input.trim() else input
    val url = if (allowBare && "://" !in address) "https://$address" else address
    val uri = runCatching { URI(url) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase() ?: return null
    val authority = uri.rawAuthority ?: return null
    val host = uri.host?.lowercase() ?: return null
    if (uri.rawUserInfo != null || uri.rawFragment != null || uri.rawQuery != null ||
        uri.rawPath !in listOf("", "/") || '%' in authority || authority.endsWith(':') ||
        uri.port != -1 && uri.port !in 1..65535) return null
    if (scheme != "https" && !(debug && scheme == "http" && host in setOf("127.0.0.1", "localhost"))) return null
    val suffix = authority.lowercase().removePrefix(host)
    if (suffix.isNotEmpty() && !suffix.matches(Regex(":[0-9]{1,5}"))) return null
    val normalized = if (host.startsWith('[')) {
        canonicalIpv6(host) ?: return null
    } else {
        val labels = host.split('.')
        if (host.length > 253 || labels.any { it.length !in 1..63 || !it.matches(Regex("[a-z0-9](?:[a-z0-9-]*[a-z0-9])?")) }) return null
        if (labels.any { it.startsWith("xn--") && !validAsciiIdn(it) }) return null
        if (labels.last().matches(Regex("[0-9]+|0x[0-9a-f]*")) &&
            (labels.size != 4 || labels.any { it.toIntOrNull() !in 0..255 || it.startsWith('0') && it.length > 1 })) return null
        host
    }
    val port = uri.port.takeUnless { it == -1 || it == if (scheme == "https") 443 else 80 }
    return "$scheme://$normalized" + (port?.let { ":$it" } ?: "")
}

private fun validAsciiIdn(label: String) = runCatching {
    val decoded = IDN.toUnicode(label, IDN.USE_STD3_ASCII_RULES)
    decoded != label && IDN.toASCII(decoded, IDN.USE_STD3_ASCII_RULES).lowercase() == label
}.getOrDefault(false)

// URI has checked the literal syntax. Expand and recompress locally, without a resolver.
private fun canonicalIpv6(host: String): String? {
    if (!host.matches(Regex("\\[[a-f0-9:.]+]"))) return null
    var literal = host.substring(1, host.lastIndex)
    if ('.' in literal) {
        val octets = literal.substringAfterLast(':').split('.').map {
            if (it.length > 1 && it.startsWith('0')) return null
            it.toIntOrNull()?.takeIf { n -> n in 0..255 } ?: return null
        }
        if (octets.size != 4) return null
        literal = literal.substringBeforeLast(':') + ":" + octets.chunked(2).joinToString(":") {
            (it[0] * 256 + it[1]).toString(16)
        }
    }
    val halves = literal.split("::")
    fun words(half: String) = half.split(':').filter { it.isNotEmpty() }.map { it.trimStart('0').ifEmpty { "0" } }
    val left = words(halves.first())
    val right = if (halves.size == 2) words(halves.last()) else emptyList()
    val gap = 8 - left.size - right.size
    if (halves.size > 2 || gap < 0 || (halves.size == 2) != (gap > 0)) return null
    val parts = left + List(gap) { "0" } + right
    var start = -1
    var length = 1
    var run = 0
    for ((index, word) in parts.withIndex()) {
        run = if (word == "0") run + 1 else 0
        if (run > length) { start = index - run + 1; length = run }
    }
    val value = if (start < 0) parts.joinToString(":")
        else parts.take(start).joinToString(":") + "::" + parts.drop(start + length).joinToString(":")
    return "[$value]"
}

internal fun endpointError(endpoint: String, debug: Boolean): String? =
    if (serverOrigin(endpoint, debug, allowBare = false) == null) "Invalid server address." else null

internal fun namespaceDigest(value: String): String =
    MessageDigest.getInstance("SHA-256").digest(value.toByteArray()).joinToString("") { "%02x".format(it) }

fun accountSettingsNamespace(prefix: String, origin: String, id: String, shared: Boolean, launchOverride: Boolean): String {
    val digest = namespaceDigest(origin)
    // Only the former release origin owns the legacy default preference files.
    if (!launchOverride && prefix == "default" && digest == "6f5bb76f7dd4fafe085f1d464b6263f5af41628de444a9bdac60e61064ff9d9c" &&
        id.matches(Regex("[a-fA-F0-9-]{36}"))) return "$prefix-${origin.hashCode()}-$id-$shared"
    return "v2-$launchOverride-${namespaceDigest(prefix)}-$digest-${namespaceDigest(id)}-$shared"
}
