package com.qzyrium.vpn.core

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import com.qzyrium.vpn.NativeCore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import okhttp3.Dns
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.ResponseBody
import okio.ByteString.Companion.decodeBase64
import java.io.File
import java.io.FileOutputStream
import java.net.InetAddress
import java.net.UnknownHostException
import java.security.MessageDigest
import java.util.Locale
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Outcome of [SafeImageLoader.fetchHttpsResult], strictly separating SSRF/policy rejections
 * (which MUST NEVER trigger a proxy fallback) from transient network errors.
 */
sealed class SafeFetchResult {
    data class Ok(val bytes: ByteArray) : SafeFetchResult()
    data class BlockedByPolicy(val reason: String) : SafeFetchResult()
    data class NetworkError(val reason: String? = null) : SafeFetchResult()
}

/**
 * Outcome of [SafeImageLoader.fetchHttpsToFile], streaming directly to disk without
 * buffering the entire payload on the JVM heap.
 */
sealed class SafeFileFetchResult {
    data class Ok(val bytesWritten: Long) : SafeFileFetchResult()
    data class BlockedByPolicy(val reason: String) : SafeFileFetchResult()
    data class NetworkError(val reason: String? = null) : SafeFileFetchResult()
}

internal class SsrfBlockedException(message: String) : UnknownHostException(message)

/**
 * Shared SSRF-safe HTTPS image fetcher, Base64 data-URI decoder, SHA-256 cache key helper,
 * and bounded `BitmapFactory` downscaler used by [BackgroundImageManager] and [ProfileLogoCache].
 */
object SafeImageLoader {
    const val DEFAULT_MAX_REDIRECTS: Int = 3
    private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)

    private val BLOCKED_HOSTNAMES = setOf(
        "localhost",
        "ip6-localhost",
        "ip6-loopback",
    )

    private val BLOCKED_HOST_SUFFIXES = listOf(
        ".localhost",
        ".local",
        ".ip6-localhost",
        ".ip6-loopback",
    )

    val safeDns: Dns = object : Dns {
        override fun lookup(hostname: String): List<InetAddress> {
            if (isBlockedHostSyntax(hostname)) {
                throw SsrfBlockedException("Blocked host: $hostname")
            }
            val normalized = normalizeHost(hostname).removePrefix("[").removeSuffix("]")
            val addresses = InetAddress.getAllByName(normalized).toList()
            if (addresses.isEmpty() || addresses.any { isBlockedAddress(it) }) {
                throw SsrfBlockedException("Blocked resolved address for $hostname")
            }
            return addresses
        }
    }

    internal fun normalizeHost(host: String): String =
        host.trim().trimEnd('.').lowercase(Locale.US)

    private fun isNumericIpv4Label(label: String): Boolean {
        if (label.isEmpty()) return false
        if (label.startsWith("0x", ignoreCase = true)) {
            return label.length > 2 && label.substring(2).all { ch ->
                ch in '0'..'9' || ch in 'a'..'f' || ch in 'A'..'F'
            }
        }
        return label.all { ch -> ch in '0'..'9' }
    }

    /**
     * Parses a strict canonical dotted-decimal IPv4 address (4 octets, 0..255, no leading zeros).
     * Returns `null` if [host] is not a canonical dotted-decimal IPv4 literal.
     */
    private fun parseCanonicalIpv4(parts: List<String>): ByteArray? {
        if (parts.size != 4) return null
        val out = ByteArray(4)
        for (i in 0 until 4) {
            val part = parts[i]
            if (part.isEmpty() || part.length > 3) return null
            if (part.length > 1 && part[0] == '0') return null
            if (!part.all { it in '0'..'9' }) return null
            val value = part.toIntOrNull() ?: return null
            if (value !in 0..255) return null
            out[i] = value.toByte()
        }
        return out
    }

    fun isBlockedHostSyntax(host: String): Boolean {
        val normalized = normalizeHost(host)
        if (normalized.isBlank()) return true
        if (normalized in BLOCKED_HOSTNAMES || BLOCKED_HOST_SUFFIXES.any { normalized.endsWith(it) }) {
            return true
        }
        val cleaned = if (normalized.startsWith("[") || normalized.endsWith("]")) {
            if (!normalized.startsWith("[") || !normalized.endsWith("]")) return true
            normalized.substring(1, normalized.length - 1).trimEnd('.')
        } else {
            normalized
        }
        if (cleaned.isBlank()) return true
        if (cleaned == "127.0.0.1" || cleaned == "::1" || cleaned == "0.0.0.0") return true

        // IPv6 literal (reject zone IDs and check address ranges)
        if (cleaned.contains(':')) {
            if (cleaned.contains('%')) return true
            NativeCore.safeIsBlockedIp(cleaned)?.let { return it }
            val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull() ?: return true
            return isBlockedAddress(addr)
        }

        // Numeric / hex / octal / shorthand IPv4 literal check:
        // e.g. `2130706433`, `0x7f000001`, `0x7f.0.0.1`, `0177.0.0.1`, `127.1`, `127.0.1`
        val parts = cleaned.split('.')
        if (parts.size in 1..4 && parts.all { isNumericIpv4Label(it) }) {
            val canonical = parseCanonicalIpv4(parts) ?: return true
            NativeCore.safeIsBlockedIp(cleaned)?.let { return it }
            return isBlockedIpv4Bytes(canonical, 0)
        }
        return false
    }

    /**
     * Checks whether an IP literal string (IPv4 or IPv6) falls into a blocked SSRF range.
     * Delegates to Rust `qzyrium_core::net::is_blocked_ip` via [NativeCore] when loaded,
     * falling back to the aligned JVM implementation for host unit tests.
     */
    fun isBlockedIp(ip: String): Boolean {
        val cleaned = ip.trim().removePrefix("[").removeSuffix("]")
        if (cleaned.isEmpty() || cleaned.contains('%')) return true
        NativeCore.safeIsBlockedIp(cleaned)?.let { return it }
        if (cleaned.contains(':')) {
            val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull() ?: return true
            return isBlockedAddress(addr)
        }
        val parts = cleaned.split('.')
        val canonical = parseCanonicalIpv4(parts) ?: return true
        return isBlockedIpv4Bytes(canonical, 0)
    }

    fun isBlockedHost(
        host: String,
        resolver: (String) -> Array<InetAddress> = InetAddress::getAllByName,
    ): Boolean {
        if (isBlockedHostSyntax(host)) return true
        val cleaned = normalizeHost(host).removePrefix("[").removeSuffix("]")
        val addrs = runCatching { resolver(cleaned) }.getOrNull() ?: return true
        return addrs.isEmpty() || addrs.any { isBlockedAddress(it) }
    }

    /**
     * Syntactic + SSRF host-policy check for external `https://` URLs (e.g. GeoIP/GeoSite mirrors).
     * Rejects `http://`, malformed URIs, embedded credentials, loopback, link-local, and private/LAN literals.
     */
    fun isValidHttpsExternalUrl(rawUrl: String): Boolean {
        val trimmed = rawUrl.trim()
        if (!trimmed.startsWith("https://", ignoreCase = true)) return false
        val httpUrl = trimmed.toHttpUrlOrNull() ?: return false
        if (!httpUrl.scheme.equals("https", ignoreCase = true)) return false
        if (httpUrl.username.isNotEmpty() || httpUrl.password.isNotEmpty()) return false
        NativeCore.safeValidateExternalUrl(trimmed, allowHttp = false)?.let { res ->
            return res.isSuccess
        }
        return !isBlockedHostSyntax(httpUrl.host)
    }

    fun isBlockedAddress(addr: InetAddress): Boolean {
        addr.hostAddress
            ?.substringBefore('%')
            ?.let { NativeCore.safeIsBlockedIp(it) }
            ?.let { return it }
        if (addr.isLoopbackAddress ||
            addr.isAnyLocalAddress ||
            addr.isSiteLocalAddress ||
            addr.isLinkLocalAddress ||
            addr.isMulticastAddress
        ) {
            return true
        }
        val raw = addr.address
        if (raw.size == 4) {
            return isBlockedIpv4Bytes(raw, 0)
        }
        if (raw.size == 16) {
            val b0 = raw[0].toInt() and 0xFF
            val b1 = raw[1].toInt() and 0xFF
            // IPv6 ULA: fc00::/7
            if ((b0 and 0xFE) == 0xFC) return true
            // IPv6 link-local: fe80::/10
            if (b0 == 0xFE && (b1 and 0xC0) == 0x80) return true
            // IPv6 site-local: fec0::/10
            if (b0 == 0xFE && (b1 and 0xC0) == 0xC0) return true
            // IPv6 6to4 transition: 2002::/16
            if (b0 == 0x20 && b1 == 0x02) return true
            // IPv6 Teredo tunneling: 2001::/32
            if (b0 == 0x20 && b1 == 0x01 && raw[2].toInt() == 0 && raw[3].toInt() == 0) return true
            // NAT64 local-use prefix: 64:ff9b:1::/48 (RFC 8215)
            val isNat64Local = raw[0] == 0x00.toByte() &&
                raw[1] == 0x64.toByte() &&
                raw[2] == 0xFF.toByte() &&
                raw[3] == 0x9B.toByte() &&
                raw[4] == 0x00.toByte() &&
                raw[5] == 0x01.toByte()
            if (isNat64Local) return true
            // NAT64 well-known prefix: 64:ff9b::/96 (RFC 6052)
            val isNat64 = raw[0] == 0x00.toByte() &&
                raw[1] == 0x64.toByte() &&
                raw[2] == 0xFF.toByte() &&
                raw[3] == 0x9B.toByte() &&
                (4 until 12).all { raw[it].toInt() == 0 }
            if (isNat64) {
                return isBlockedIpv4Bytes(raw, 12)
            }
            // IPv4-translated IPv6: ::ffff:0:0/96 (RFC 2765)
            val isV4Translated = (0 until 8).all { raw[it].toInt() == 0 } &&
                (raw[8].toInt() and 0xFF) == 0xFF &&
                (raw[9].toInt() and 0xFF) == 0xFF &&
                raw[10].toInt() == 0 &&
                raw[11].toInt() == 0
            if (isV4Translated) {
                return isBlockedIpv4Bytes(raw, 12)
            }
            // IPv4-mapped IPv6 (::ffff:0:0/96) or IPv4-compatible IPv6 (::/96)
            val allZeroPrefix = (0 until 10).all { raw[it].toInt() == 0 }
            if (allZeroPrefix) {
                val isV4Mapped = (raw[10].toInt() and 0xFF) == 0xFF && (raw[11].toInt() and 0xFF) == 0xFF
                val isV4Compat = raw[10].toInt() == 0 && raw[11].toInt() == 0
                if (isV4Mapped || isV4Compat) {
                    return isBlockedIpv4Bytes(raw, 12)
                }
            }
        }
        return false
    }

    private fun isBlockedIpv4Bytes(bytes: ByteArray, offset: Int): Boolean {
        val b0 = bytes[offset].toInt() and 0xFF
        val b1 = bytes[offset + 1].toInt() and 0xFF
        val b2 = bytes[offset + 2].toInt() and 0xFF
        return when {
            b0 == 0 -> true // 0.0.0.0/8
            b0 == 10 -> true // 10.0.0.0/8 (RFC1918)
            b0 == 100 && b1 in 64..127 -> true // 100.64.0.0/10 (CGNAT)
            b0 == 127 -> true // 127.0.0.0/8 (loopback)
            b0 == 169 && b1 == 254 -> true // 169.254.0.0/16 (link-local)
            b0 == 172 && b1 in 16..31 -> true // 172.16.0.0/12 (RFC1918)
            b0 == 192 && b1 == 0 && (b2 == 0 || b2 == 2) -> true // 192.0.0.0/24 & 192.0.2.0/24
            b0 == 192 && b1 == 168 -> true // 192.168.0.0/16 (RFC1918)
            b0 == 198 && (b1 == 18 || b1 == 19) -> true // 198.18.0.0/15 (benchmarking / Qzyrium TUN & mapdns)
            b0 == 198 && b1 == 51 && b2 == 100 -> true // 198.51.100.0/24 (TEST-NET-2)
            b0 == 203 && b1 == 0 && b2 == 113 -> true // 203.0.113.0/24 (TEST-NET-3)
            b0 >= 224 -> true // multicast & reserved
            else -> false
        }
    }

    fun decodeBase64DataImage(src: String, maxBytes: Int): ByteArray? {
        if (maxBytes <= 0) return null
        if (!src.startsWith("data:image/", ignoreCase = true)) return null
        val commaIdx = src.indexOf("base64,", ignoreCase = true)
        if (commaIdx < 0) return null
        val b64 = src.substring(commaIdx + "base64,".length).filterNot { it.isWhitespace() }
        if (b64.isEmpty() || b64.length > maxBytes * 2) return null
        val androidDecoded: ByteArray? = runCatching {
            @Suppress("USELESS_CAST")
            Base64.decode(b64, Base64.DEFAULT) as ByteArray?
        }.getOrNull()
        val decoded = androidDecoded ?: b64.decodeBase64()?.toByteArray() ?: return null
        return decoded.takeIf { it.isNotEmpty() && it.size <= maxBytes }
    }

    private suspend fun <T> executeHttpsSafe(
        client: OkHttpClient,
        initialUrl: String,
        maxBytes: Long,
        checkDnsLocally: Boolean,
        maxRedirects: Int,
        acceptHeader: String?,
        resolver: (String) -> Array<InetAddress>,
        onBlocked: (String) -> T,
        onNetworkError: (String?) -> T,
        consumeBody: (ResponseBody) -> T,
    ): T {
        var currentRawUrl = initialUrl.trim()
        var currentHttpUrl: HttpUrl? = null
        for (hop in 0..maxRedirects) {
            currentCoroutineContext().ensureActive()
            val httpUrl = currentHttpUrl ?: run {
                if (!currentRawUrl.startsWith("https://", ignoreCase = true)) {
                    return onBlocked("Only https:// URLs are allowed")
                }
                currentRawUrl.toHttpUrlOrNull()
                    ?: return onBlocked("Malformed URL")
            }
            if (!httpUrl.scheme.equals("https", ignoreCase = true)) {
                return onBlocked("Only https scheme is allowed")
            }
            if (httpUrl.username.isNotEmpty() || httpUrl.password.isNotEmpty()) {
                return onBlocked("URL must not contain embedded credentials")
            }
            val host = httpUrl.host
            if (isBlockedHostSyntax(host)) {
                return onBlocked("Blocked host: $host")
            }

            // Always check local DNS when direct, and also check local DNS on redirect hops during
            // proxied fallback (blocking private/loopback targets while tolerating UnknownHostException).
            val shouldCheckDns = checkDnsLocally || hop > 0
            if (shouldCheckDns) {
                val cleaned = normalizeHost(host).removePrefix("[").removeSuffix("]")
                val addrs = try {
                    resolver(cleaned)
                } catch (e: SsrfBlockedException) {
                    return onBlocked(e.message ?: "Blocked resolved address for $host")
                } catch (e: UnknownHostException) {
                    if (checkDnsLocally) {
                        return onNetworkError(e.message ?: "DNS lookup failed")
                    }
                    null
                } catch (e: Throwable) {
                    if (e is CancellationException) throw e
                    if (checkDnsLocally) {
                        return onNetworkError(e.message)
                    }
                    null
                }
                if (addrs != null) {
                    if (addrs.isEmpty()) {
                        if (checkDnsLocally) {
                            return onNetworkError("Empty DNS response for $host")
                        }
                    } else if (addrs.any { isBlockedAddress(it) }) {
                        return onBlocked("Blocked resolved address for $host")
                    }
                }
            }

            val reqBuilder = Request.Builder()
                .url(httpUrl)
                .header("User-Agent", "QzyriumClash/Android")
            if (!acceptHeader.isNullOrBlank()) {
                reqBuilder.header("Accept", acceptHeader)
            }

            val response = try {
                client.newCall(reqBuilder.build()).awaitResponse()
            } catch (e: SsrfBlockedException) {
                return onBlocked(e.message ?: "Blocked by DNS SSRF policy")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                return onNetworkError(e.message)
            }

            var nextRedirect: HttpUrl? = null
            var hasTerminalResult = false
            var terminalResult: T? = null
            response.use { resp ->
                if (resp.code in REDIRECT_STATUS_CODES) {
                    if (hop == maxRedirects) {
                        terminalResult = onNetworkError("Too many redirects")
                        hasTerminalResult = true
                        return@use
                    }
                    val loc = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
                    if (loc == null) {
                        terminalResult = onNetworkError("Missing redirect location")
                        hasTerminalResult = true
                        return@use
                    }
                    val resolved = httpUrl.resolve(loc)
                    if (resolved == null) {
                        terminalResult = onBlocked("Invalid redirect URL")
                        hasTerminalResult = true
                        return@use
                    }
                    nextRedirect = resolved
                    return@use
                }
                if (!resp.isSuccessful) {
                    terminalResult = onNetworkError("HTTP ${resp.code}")
                    hasTerminalResult = true
                    return@use
                }
                val body = resp.body
                if (body == null) {
                    terminalResult = onNetworkError("Empty response body")
                    hasTerminalResult = true
                    return@use
                }
                if (body.contentLength() > maxBytes) {
                    terminalResult = onBlocked("Response exceeds $maxBytes byte limit")
                    hasTerminalResult = true
                    return@use
                }
                terminalResult = consumeBody(body)
                hasTerminalResult = true
            }
            if (hasTerminalResult) {
                @Suppress("UNCHECKED_CAST")
                return terminalResult as T
            }
            currentHttpUrl = nextRedirect ?: return onNetworkError("Missing redirect target")
            currentRawUrl = currentHttpUrl.toString()
        }
        return onNetworkError("Too many redirects")
    }

    suspend fun fetchHttpsResult(
        client: OkHttpClient,
        initialUrl: String,
        maxBytes: Int,
        checkDnsLocally: Boolean,
        maxRedirects: Int = DEFAULT_MAX_REDIRECTS,
        acceptHeader: String? = null,
        resolver: (String) -> Array<InetAddress> = InetAddress::getAllByName,
    ): SafeFetchResult = executeHttpsSafe(
        client = client,
        initialUrl = initialUrl,
        maxBytes = maxBytes.toLong(),
        checkDnsLocally = checkDnsLocally,
        maxRedirects = maxRedirects,
        acceptHeader = acceptHeader,
        resolver = resolver,
        onBlocked = { SafeFetchResult.BlockedByPolicy(it) },
        onNetworkError = { SafeFetchResult.NetworkError(it) },
        consumeBody = { body ->
            body.byteStream().use { input ->
                try {
                    SafeFetchResult.Ok(FileIoUtils.readBytesBounded(input, maxBytes.toLong()))
                } catch (e: IllegalArgumentException) {
                    SafeFetchResult.BlockedByPolicy(e.message ?: "Response exceeds size limit")
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Throwable) {
                    SafeFetchResult.NetworkError(e.message)
                }
            }
        },
    )

    suspend fun fetchHttpsToFile(
        client: OkHttpClient,
        initialUrl: String,
        destFile: File,
        maxBytes: Long,
        checkDnsLocally: Boolean,
        maxRedirects: Int = DEFAULT_MAX_REDIRECTS,
        acceptHeader: String? = null,
        resolver: (String) -> Array<InetAddress> = InetAddress::getAllByName,
    ): SafeFileFetchResult = executeHttpsSafe(
        client = client,
        initialUrl = initialUrl,
        maxBytes = maxBytes,
        checkDnsLocally = checkDnsLocally,
        maxRedirects = maxRedirects,
        acceptHeader = acceptHeader,
        resolver = resolver,
        onBlocked = { SafeFileFetchResult.BlockedByPolicy(it) },
        onNetworkError = { SafeFileFetchResult.NetworkError(it) },
        consumeBody = { body ->
            destFile.parentFile?.mkdirs()
            try {
                val written = body.byteStream().use { input ->
                    FileOutputStream(destFile).use { output ->
                        val count = FileIoUtils.copyBounded(
                            input = input,
                            output = output,
                            maxBytes = maxBytes,
                            limitErrorMessage = { "Response exceeds $maxBytes byte limit" },
                        )
                        output.flush()
                        count
                    }
                }
                SafeFileFetchResult.Ok(written)
            } catch (e: IllegalArgumentException) {
                destFile.delete()
                SafeFileFetchResult.BlockedByPolicy(e.message ?: "Response exceeds size limit")
            } catch (e: CancellationException) {
                destFile.delete()
                throw e
            } catch (e: Throwable) {
                destFile.delete()
                SafeFileFetchResult.NetworkError(e.message)
            }
        },
    )

    fun sha256CacheKey(source: String, byteCount: Int = 16): String =
        MessageDigest.getInstance("SHA-256")
            .digest(source.toByteArray(Charsets.UTF_8))
            .take(byteCount)
            .joinToString("") { "%02x".format(it) }

    fun decodeBoundedBitmap(
        bytes: ByteArray,
        maxEdgePx: Int,
        maxSourceDimPx: Int,
        maxSourcePixels: Long = Long.MAX_VALUE,
    ): Bitmap? = runCatching {
        if (bytes.isEmpty() || maxEdgePx <= 0 || maxSourceDimPx <= 0) return@runCatching null

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val outW = bounds.outWidth
        val outH = bounds.outHeight
        if (outW <= 0 || outH <= 0 ||
            outW > maxSourceDimPx || outH > maxSourceDimPx ||
            outW.toLong() * outH.toLong() > maxSourcePixels
        ) {
            return@runCatching null
        }

        var sample = 1
        while (max(outW / sample, outH / sample) > maxEdgePx * 2) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return@runCatching null
        scaleDownIfNeeded(decoded, maxEdgePx)
    }.getOrNull()

    /**
     * Streaming/direct file decoder backed by [BitmapFactory.decodeFile] so callers never allocate
     * an intermediate full-file `ByteArray` on the JVM heap.
     */
    fun decodeBoundedFileBitmap(
        file: File,
        maxEdgePx: Int,
        maxSourceDimPx: Int,
        maxSourcePixels: Long = Long.MAX_VALUE,
    ): Bitmap? = runCatching {
        if (!file.isFile || file.length() <= 0L || maxEdgePx <= 0 || maxSourceDimPx <= 0) {
            return@runCatching null
        }
        val path = file.absolutePath
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, bounds)
        val outW = bounds.outWidth
        val outH = bounds.outHeight
        if (outW <= 0 || outH <= 0 ||
            outW > maxSourceDimPx || outH > maxSourceDimPx ||
            outW.toLong() * outH.toLong() > maxSourcePixels
        ) {
            return@runCatching null
        }

        var sample = 1
        while (max(outW / sample, outH / sample) > maxEdgePx * 2) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val decoded = BitmapFactory.decodeFile(path, opts) ?: return@runCatching null
        scaleDownIfNeeded(decoded, maxEdgePx)
    }.getOrNull()

    private fun scaleDownIfNeeded(decoded: Bitmap, maxEdgePx: Int): Bitmap {
        val maxSide = max(decoded.width, decoded.height)
        if (maxSide <= maxEdgePx) return decoded

        val scale = maxEdgePx.toFloat() / maxSide.toFloat()
        val targetW = max(1, (decoded.width * scale).roundToInt())
        val targetH = max(1, (decoded.height * scale).roundToInt())
        val scaled = try {
            Bitmap.createScaledBitmap(decoded, targetW, targetH, true)
        } catch (t: Throwable) {
            decoded.recycle()
            throw t
        }
        if (scaled !== decoded) decoded.recycle()
        return scaled
    }
}
