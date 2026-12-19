package com.qzyrium.vpn.core

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import java.net.InetAddress
import java.net.URI
import java.net.UnknownHostException
import java.security.MessageDigest
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Shared SSRF-safe HTTPS image fetcher, Base64 data-URI decoder, SHA-256 cache key helper,
 * and bounded `BitmapFactory` downscaler used by [BackgroundImageManager] and [ProfileLogoCache].
 */
object SafeImageLoader {
    const val DEFAULT_MAX_REDIRECTS: Int = 3
    private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)

    val safeDns: Dns = object : Dns {
        override fun lookup(hostname: String): List<InetAddress> {
            val lower = hostname.lowercase()
            if (lower == "localhost" || lower.endsWith(".localhost") || lower.endsWith(".local")) {
                throw UnknownHostException("Blocked host: $hostname")
            }
            val addresses = InetAddress.getAllByName(hostname).toList()
            if (addresses.isEmpty() || addresses.any { isBlockedAddress(it) }) {
                throw UnknownHostException("Blocked resolved address for $hostname")
            }
            return addresses
        }
    }

    fun isBlockedHostSyntax(host: String): Boolean {
        val lower = host.lowercase()
        if (lower.isBlank() || lower == "localhost" || lower.endsWith(".localhost") || lower.endsWith(".local")) {
            return true
        }
        val cleaned = lower.trim('[', ']')
        if (cleaned == "127.0.0.1" || cleaned == "::1" || cleaned == "0.0.0.0") return true
        // Reject raw private/loopback IP literals even when routing through a local proxy.
        val isIpLiteral = cleaned.all { it.isDigit() || it == '.' } || cleaned.contains(':')
        if (isIpLiteral) {
            val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull() ?: return true
            return isBlockedAddress(addr)
        }
        return false
    }

    fun isBlockedHost(host: String): Boolean {
        val lower = host.lowercase()
        if (lower.isBlank() || lower == "localhost" || lower.endsWith(".localhost") || lower.endsWith(".local")) {
            return true
        }
        val cleaned = lower.trim('[', ']')
        val addrs = runCatching { InetAddress.getAllByName(cleaned) }.getOrNull() ?: return true
        return addrs.isEmpty() || addrs.any { isBlockedAddress(it) }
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
        if (!src.startsWith("data:image/", ignoreCase = true)) return null
        val commaIdx = src.indexOf("base64,", ignoreCase = true)
        if (commaIdx < 0) return null
        val b64 = src.substring(commaIdx + "base64,".length).filterNot { it.isWhitespace() }
        if (b64.length > maxBytes * 2) return null
        val decoded = runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull() ?: return null
        return decoded.takeIf { it.size <= maxBytes }
    }

    fun fetchHttpsBytes(
        client: OkHttpClient,
        initialUrl: String,
        maxBytes: Int,
        checkDnsLocally: Boolean,
        maxRedirects: Int = DEFAULT_MAX_REDIRECTS,
        acceptHeader: String? = null,
    ): ByteArray? {
        var currentUrl = initialUrl
        for (hop in 0..maxRedirects) {
            if (!currentUrl.startsWith("https://", ignoreCase = true)) return null
            val uri = runCatching { URI(currentUrl) }.getOrNull() ?: return null
            if (!uri.scheme.equals("https", ignoreCase = true)) return null
            val host = uri.host?.lowercase() ?: return null
            if (isBlockedHostSyntax(host)) return null
            if (checkDnsLocally && isBlockedHost(host)) return null

            val reqBuilder = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", "QzyriumClash/Android")
            if (!acceptHeader.isNullOrBlank()) {
                reqBuilder.header("Accept", acceptHeader)
            }

            client.newCall(reqBuilder.build()).execute().use { resp ->
                if (resp.code in REDIRECT_STATUS_CODES) {
                    if (hop == maxRedirects) return null
                    val loc = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() } ?: return null
                    currentUrl = runCatching { uri.resolve(loc).toString() }.getOrNull() ?: return null
                    return@use
                }
                if (!resp.isSuccessful) return null
                val body = resp.body ?: return null
                if (body.contentLength() > maxBytes) return null
                return body.byteStream().use { input ->
                    runCatching { FileIoUtils.readBytesBounded(input, maxBytes.toLong()) }.getOrNull()
                }
            }
        }
        return null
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
