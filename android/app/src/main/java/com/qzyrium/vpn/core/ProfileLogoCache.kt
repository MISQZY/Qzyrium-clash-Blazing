package com.qzyrium.vpn.core

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Dns
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.net.InetAddress
import java.net.URI
import java.net.UnknownHostException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Lightweight disk + LRU memory cache for subscription provider logos parsed from
 * `profile-logo` / `x-profile-logo` HTTP headers (supports `https://` and
 * `data:image/...;base64,...`).
 *
 * All bitmaps are downscaled to at most 96x96 px (~36 KiB each) so memory stays minimal.
 */
object ProfileLogoCache {
    private const val MAX_DIM_PX = 96
    private const val MAX_IMAGE_DIM_PX = 4096
    private const val MAX_IMAGE_PIXELS = 16_000_000L
    private const val MAX_DOWNLOAD_BYTES = 2 * 1024 * 1024 // 2 MiB
    private const val MAX_MEMORY_ITEMS = 64
    private const val MAX_REDIRECTS = 3

    private val memoryCache = object : LruCache<String, ImageBitmap>(MAX_MEMORY_ITEMS) {}
    private val failedKeys = mutableSetOf<String>()
    private val inFlight = mutableMapOf<String, CompletableDeferred<ImageBitmap?>>()
    private val cacheLock = Any()
    @Volatile
    private var cachedProxyPort: Int = -1
    @Volatile
    private var cachedProxyClient: OkHttpClient? = null

    private val safeDns = object : Dns {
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

    private val logoBaseClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(10, TimeUnit.SECONDS)
            .callTimeout(12, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }

    private val logoHttpClient by lazy {
        logoBaseClient.newBuilder()
            .dns(safeDns)
            .build()
    }

    fun peek(logoSource: String?): ImageBitmap? {
        val key = logoSource?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        return synchronized(cacheLock) { memoryCache.get(key) }
    }

    fun clearMemory() {
        synchronized(cacheLock) {
            memoryCache.evictAll()
            failedKeys.clear()
        }
    }

    fun clearFailed() {
        synchronized(cacheLock) {
            failedKeys.clear()
        }
    }

    private fun proxiedHttpClient(port: Int): OkHttpClient {
        val existing = cachedProxyClient
        if (existing != null && cachedProxyPort == port) return existing
        return synchronized(cacheLock) {
            val cur = cachedProxyClient
            if (cur != null && cachedProxyPort == port) {
                cur
            } else {
                val created = NetworkClients.withLocalProxy(logoBaseClient, port)
                cachedProxyPort = port
                cachedProxyClient = created
                created
            }
        }
    }

    suspend fun loadOrFetch(
        context: Context,
        logoSource: String?,
        forceRefresh: Boolean = false,
        proxyPort: Int? = null,
    ): ImageBitmap? = withContext(Dispatchers.IO) {
        val src = logoSource?.trim()?.takeIf { it.isNotEmpty() } ?: return@withContext null
        val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }
        val failKey = if (validProxyPort != null) "proxy:$src" else "direct:$src"
        val flightKey = if (forceRefresh) "force:$failKey" else failKey

        var ownDeferred: CompletableDeferred<ImageBitmap?>? = null
        val existingDeferred: CompletableDeferred<ImageBitmap?>? = synchronized(cacheLock) {
            if (!forceRefresh) {
                memoryCache.get(src)?.let { return@withContext it }
                if (failKey in failedKeys) return@withContext null
            }
            inFlight[flightKey] ?: CompletableDeferred<ImageBitmap?>().also {
                inFlight[flightKey] = it
                ownDeferred = it
            }.let { null }
        }
        if (existingDeferred != null) {
            return@withContext existingDeferred.await()
        }

        val deferred = ownDeferred!!
        try {
            val result = decodeOrDownload(context.applicationContext, src, validProxyPort, failKey, forceRefresh)
            deferred.complete(result)
            result
        } catch (t: Throwable) {
            deferred.complete(null)
            throw t
        } finally {
            synchronized(cacheLock) {
                if (inFlight[flightKey] === deferred) {
                    inFlight.remove(flightKey)
                }
            }
        }
    }

    private fun decodeOrDownload(
        appContext: Context,
        src: String,
        validProxyPort: Int?,
        failKey: String,
        forceRefresh: Boolean,
    ): ImageBitmap? {
        val cacheFile = cacheFileFor(appContext, src)
        if (!forceRefresh && cacheFile.exists() && cacheFile.length() > 0L) {
            decodeScaledBitmap(cacheFile.readBytes())?.let { bmp ->
                val img = bmp.asImageBitmap()
                synchronized(cacheLock) {
                    failedKeys.remove("direct:$src")
                    failedKeys.remove("proxy:$src")
                    memoryCache.put(src, img)
                }
                return img
            }
        }

        val rawBytes = runCatching { fetchRawBytes(src, validProxyPort) }.getOrNull()
        val decoded = rawBytes?.let { decodeScaledBitmap(it) }
        if (decoded == null) {
            synchronized(cacheLock) { failedKeys.add(failKey) }
            return null
        }

        // Persist compact 96x96 PNG to disk so future launches load instantaneously offline.
        runCatching {
            FileIoUtils.writeAtomic(cacheFile, allowCopyFallback = true) { out ->
                decoded.compress(Bitmap.CompressFormat.PNG, 95, out)
            }
        }

        val img = decoded.asImageBitmap()
        synchronized(cacheLock) {
            failedKeys.remove("direct:$src")
            failedKeys.remove("proxy:$src")
            memoryCache.put(src, img)
        }
        return img
    }

    private fun cacheFileFor(appContext: Context, src: String): File {
        val dir = File(File(appContext.filesDir, "qzyrium"), "logos")
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(src.toByteArray(Charsets.UTF_8))
            .take(16)
            .joinToString("") { "%02x".format(it) }
        return File(dir, "$digest.png")
    }

    private fun fetchRawBytes(src: String, proxyPort: Int?): ByteArray? {
        if (src.startsWith("data:image/", ignoreCase = true)) {
            val commaIdx = src.indexOf("base64,", ignoreCase = true)
            if (commaIdx < 0) return null
            val b64 = src.substring(commaIdx + "base64,".length).filterNot { it.isWhitespace() }
            if (b64.length > MAX_DOWNLOAD_BYTES * 2) return null
            return runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull()
        }
        if (!src.startsWith("https://", ignoreCase = true)) {
            return null
        }
        // Try direct first; if unreachable/blocked and VPN proxy is running, fall back via local Mihomo proxy.
        val direct = runCatching { fetchHttpsWithSafeRedirects(logoHttpClient, src, checkDnsLocally = true) }.getOrNull()
        if (direct != null) return direct
        if (proxyPort != null) {
            return runCatching {
                fetchHttpsWithSafeRedirects(proxiedHttpClient(proxyPort), src, checkDnsLocally = false)
            }.getOrNull()
        }
        return null
    }

    private fun fetchHttpsWithSafeRedirects(
        client: OkHttpClient,
        initialUrl: String,
        checkDnsLocally: Boolean,
    ): ByteArray? {
        var currentUrl = initialUrl
        for (hop in 0..MAX_REDIRECTS) {
            if (!currentUrl.startsWith("https://", ignoreCase = true)) return null
            val uri = runCatching { URI(currentUrl) }.getOrNull() ?: return null
            val host = uri.host?.lowercase() ?: return null
            if (isBlockedHostSyntax(host)) return null
            if (checkDnsLocally && isBlockedHost(host)) return null

            val req = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", "QzyriumClash/Android")
                .header("Accept", "image/*,*/*;q=0.8")
                .build()
            client.newCall(req).execute().use { resp ->
                if (resp.code in setOf(301, 302, 303, 307, 308)) {
                    val loc = resp.header("Location")?.trim() ?: return null
                    val resolved = runCatching { uri.resolve(loc).toString() }.getOrNull() ?: return null
                    currentUrl = resolved
                    return@use
                }
                if (!resp.isSuccessful) return null
                val body = resp.body ?: return null
                if (body.contentLength() > MAX_DOWNLOAD_BYTES) return null
                return body.byteStream().use { input ->
                    runCatching { FileIoUtils.readBytesBounded(input, MAX_DOWNLOAD_BYTES.toLong()) }.getOrNull()
                }
            }
        }
        return null
    }

    private fun isBlockedHostSyntax(host: String): Boolean {
        if (host.isBlank() || host == "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) {
            return true
        }
        val cleaned = host.trim('[', ']')
        if (cleaned == "127.0.0.1" || cleaned == "::1" || cleaned == "0.0.0.0") return true
        // Reject raw private/loopback IP literals even when routing through proxy
        val isIpLiteral = cleaned.all { it.isDigit() || it == '.' } || cleaned.contains(':')
        if (isIpLiteral) {
            val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull() ?: return true
            return isBlockedAddress(addr)
        }
        return false
    }

    private fun isBlockedHost(host: String): Boolean {
        if (host == "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) return true
        val cleaned = host.trim('[', ']')
        val addrs = runCatching { InetAddress.getAllByName(cleaned) }.getOrNull() ?: return true
        return addrs.isEmpty() || addrs.any { isBlockedAddress(it) }
    }

    private fun isBlockedAddress(addr: InetAddress): Boolean {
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
        return when {
            b0 == 0 -> true // 0.0.0.0/8
            b0 == 10 -> true // 10.0.0.0/8 (RFC1918)
            b0 == 100 && b1 in 64..127 -> true // 100.64.0.0/10 (CGNAT)
            b0 == 127 -> true // 127.0.0.0/8 (loopback)
            b0 == 169 && b1 == 254 -> true // 169.254.0.0/16 (link-local)
            b0 == 172 && b1 in 16..31 -> true // 172.16.0.0/12 (RFC1918)
            b0 == 192 && b1 == 168 -> true // 192.168.0.0/16 (RFC1918)
            b0 >= 224 -> true // multicast & reserved
            else -> false
        }
    }

    private fun decodeScaledBitmap(raw: ByteArray): Bitmap? = runCatching {
        if (raw.isEmpty()) return@runCatching null
        // Extract embedded PNG if the provider returned a Windows .ico favicon container.
        val bytes = extractEmbeddedPngFromIco(raw) ?: raw

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val outW = bounds.outWidth
        val outH = bounds.outHeight
        if (outW <= 0 || outH <= 0 ||
            outW > MAX_IMAGE_DIM_PX || outH > MAX_IMAGE_DIM_PX ||
            outW.toLong() * outH.toLong() > MAX_IMAGE_PIXELS
        ) {
            return@runCatching null
        }

        var sample = 1
        while (outW / (sample * 2) >= MAX_DIM_PX || outH / (sample * 2) >= MAX_DIM_PX) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return@runCatching null
        val maxSide = max(decoded.width, decoded.height)
        if (maxSide <= MAX_DIM_PX) return@runCatching decoded

        val scale = MAX_DIM_PX.toFloat() / maxSide.toFloat()
        val targetW = (decoded.width * scale).roundToInt().coerceAtLeast(1)
        val targetH = (decoded.height * scale).roundToInt().coerceAtLeast(1)
        val scaled = try {
            Bitmap.createScaledBitmap(decoded, targetW, targetH, true)
        } catch (t: Throwable) {
            decoded.recycle()
            throw t
        }
        if (scaled !== decoded) decoded.recycle()
        scaled
    }.getOrNull()

    private fun extractEmbeddedPngFromIco(raw: ByteArray): ByteArray? {
        if (raw.size < 22) return null
        // ICO signature: 00 00 01 00
        if (raw[0].toInt() != 0 || raw[1].toInt() != 0 || raw[2].toInt() != 1 || raw[3].toInt() != 0) {
            return null
        }
        // Search for PNG magic header (\x89PNG\r\n\x1a\n) inside ICO payload
        for (i in 6 until raw.size - 8) {
            if (raw[i] == 0x89.toByte() &&
                raw[i + 1] == 0x50.toByte() &&
                raw[i + 2] == 0x4E.toByte() &&
                raw[i + 3] == 0x47.toByte() &&
                raw[i + 4] == 0x0D.toByte() &&
                raw[i + 5] == 0x0A.toByte() &&
                raw[i + 6] == 0x1A.toByte() &&
                raw[i + 7] == 0x0A.toByte()
            ) {
                return raw.copyOfRange(i, raw.size)
            }
        }
        return null
    }
}
