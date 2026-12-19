package com.qzyrium.vpn.core

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import kotlinx.coroutines.CancellationException
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import okio.ByteString.Companion.decodeBase64
import java.net.InetAddress
import java.net.URI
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
            val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull() ?: return true
            return isBlockedAddress(addr)
        }

        // Numeric / hex / octal / shorthand IPv4 literal check:
        // e.g. `2130706433`, `0x7f000001`, `0x7f.0.0.1`, `0177.0.0.1`, `127.1`, `127.0.1`
        val parts = cleaned.split('.')
        if (parts.size in 1..4 && parts.all { isNumericIpv4Label(it) }) {
            val canonical = parseCanonicalIpv4(parts) ?: return true
            return isBlockedIpv4Bytes(canonical, 0)
        }
        return false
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
        val uri = runCatching { URI(trimmed) }.getOrNull() ?: return false
        if (!uri.scheme.equals("https", ignoreCase = true)) return false
        if (uri.rawUserInfo != null) return false
        val host = uri.host ?: return false
        return !isBlockedHostSyntax(host)
    }

    fun isBlockedAddress(addr: InetAddress): Boolean {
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

    fun fetchHttpsResult(
        client: OkHttpClient,
        initialUrl: String,
        maxBytes: Int,
        checkDnsLocally: Boolean,
        maxRedirects: Int = DEFAULT_MAX_REDIRECTS,
        acceptHeader: String? = null,
        resolver: (String) -> Array<InetAddress> = InetAddress::getAllByName,
    ): SafeFetchResult {
        var currentUrl = initialUrl
        for (hop in 0..maxRedirects) {
            if (!currentUrl.startsWith("https://", ignoreCase = true)) {
                return SafeFetchResult.BlockedByPolicy("Only https:// URLs are allowed")
            }
            val uri = runCatching { URI(currentUrl) }.getOrNull()
                ?: return SafeFetchResult.BlockedByPolicy("Malformed URL")
            if (!uri.scheme.equals("https", ignoreCase = true)) {
                return SafeFetchResult.BlockedByPolicy("Only https scheme is allowed")
            }
            val host = uri.host
                ?: return SafeFetchResult.BlockedByPolicy("Missing URL host")
            if (isBlockedHostSyntax(host)) {
                return SafeFetchResult.BlockedByPolicy("Blocked host: $host")
            }
            if (checkDnsLocally) {
                val cleaned = normalizeHost(host).removePrefix("[").removeSuffix("]")
                val addrs = try {
                    resolver(cleaned)
                } catch (e: SsrfBlockedException) {
                    return SafeFetchResult.BlockedByPolicy(e.message ?: "Blocked resolved address for $host")
                } catch (e: UnknownHostException) {
                    return SafeFetchResult.NetworkError(e.message ?: "DNS lookup failed")
                } catch (e: Throwable) {
                    if (e is CancellationException) throw e
                    return SafeFetchResult.NetworkError(e.message)
                }
                if (addrs.isEmpty()) {
                    return SafeFetchResult.NetworkError("Empty DNS response for $host")
                }
                if (addrs.any { isBlockedAddress(it) }) {
                    return SafeFetchResult.BlockedByPolicy("Blocked resolved address for $host")
                }
            }

            val reqBuilder = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", "QzyriumClash/Android")
            if (!acceptHeader.isNullOrBlank()) {
                reqBuilder.header("Accept", acceptHeader)
            }

            val response = try {
                client.newCall(reqBuilder.build()).execute()
            } catch (e: SsrfBlockedException) {
                return SafeFetchResult.BlockedByPolicy(e.message ?: "Blocked by DNS SSRF policy")
            } catch (e: Throwable) {
                if (e is CancellationException) throw e
                return SafeFetchResult.NetworkError(e.message)
            }

            var nextRedirectUrl: String? = null
            val hopResult: SafeFetchResult? = response.use { resp ->
                if (resp.code in REDIRECT_STATUS_CODES) {
                    if (hop == maxRedirects) {
                        return@use SafeFetchResult.NetworkError("Too many redirects")
                    }
                    val loc = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
                        ?: return@use SafeFetchResult.NetworkError("Missing redirect location")
                    val resolved = runCatching { uri.resolve(loc).toString() }.getOrNull()
                        ?: return@use SafeFetchResult.BlockedByPolicy("Invalid redirect URL")
                    nextRedirectUrl = resolved
                    return@use null
                }
                if (!resp.isSuccessful) {
                    return@use SafeFetchResult.NetworkError("HTTP ${resp.code}")
                }
                val body = resp.body ?: return@use SafeFetchResult.NetworkError("Empty response body")
                if (body.contentLength() > maxBytes) {
                    return@use SafeFetchResult.BlockedByPolicy("Response exceeds $maxBytes byte limit")
                }
                body.byteStream().use { input ->
                    try {
                        SafeFetchResult.Ok(FileIoUtils.readBytesBounded(input, maxBytes.toLong()))
                    } catch (e: IllegalArgumentException) {
                        SafeFetchResult.BlockedByPolicy(e.message ?: "Response exceeds size limit")
                    } catch (e: Throwable) {
                        if (e is CancellationException) throw e
                        SafeFetchResult.NetworkError(e.message)
                    }
                }
            }
            if (hopResult != null) return hopResult
            currentUrl = nextRedirectUrl ?: return SafeFetchResult.NetworkError("Missing redirect target")
        }
        return SafeFetchResult.NetworkError("Too many redirects")
    }

    fun fetchHttpsBytes(
        client: OkHttpClient,
        initialUrl: String,
        maxBytes: Int,
        checkDnsLocally: Boolean,
        maxRedirects: Int = DEFAULT_MAX_REDIRECTS,
        acceptHeader: String? = null,
    ): ByteArray? = when (
        val res = fetchHttpsResult(
            client = client,
            initialUrl = initialUrl,
            maxBytes = maxBytes,
            checkDnsLocally = checkDnsLocally,
            maxRedirects = maxRedirects,
            acceptHeader = acceptHeader,
        )
    ) {
        is SafeFetchResult.Ok -> res.bytes
        is SafeFetchResult.BlockedByPolicy, is SafeFetchResult.NetworkError -> null
    }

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
        val maxSide = max(decoded.width, decoded.height)
        if (maxSide <= maxEdgePx) return@runCatching decoded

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
        scaled
    }.getOrNull()
}
