package com.qzyrium.vpn.core

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Request
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetAddress
import java.net.URI
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Lightweight disk + LRU memory cache for subscription provider logos parsed from
 * `profile-logo` / `x-profile-logo` HTTP headers (supports `https://`, `http://`,
 * and `data:image/...;base64,...`).
 *
 * All bitmaps are downscaled to at most 96x96 px (~36 KiB each) so memory stays minimal.
 */
object ProfileLogoCache {
    private const val MAX_DIM_PX = 96
    private const val MAX_DOWNLOAD_BYTES = 2 * 1024 * 1024 // 2 MiB
    private const val MAX_MEMORY_ITEMS = 12

    private val memoryCache = object : LruCache<String, ImageBitmap>(MAX_MEMORY_ITEMS) {}
    private val failedKeys = mutableSetOf<String>()
    private val cacheLock = Any()

    private val logoHttpClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(10, TimeUnit.SECONDS)
            .callTimeout(12, TimeUnit.SECONDS)
            .followRedirects(true)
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

    suspend fun loadOrFetch(
        context: Context,
        logoSource: String?,
        forceRefresh: Boolean = false,
    ): ImageBitmap? = withContext(Dispatchers.IO) {
        val src = logoSource?.trim()?.takeIf { it.isNotEmpty() } ?: return@withContext null
        if (!forceRefresh) {
            synchronized(cacheLock) {
                memoryCache.get(src)?.let { return@withContext it }
                if (src in failedKeys) return@withContext null
            }
        }

        val cacheFile = cacheFileFor(context.applicationContext, src)
        if (!forceRefresh && cacheFile.exists() && cacheFile.length() > 0L) {
            decodeScaledBitmap(cacheFile.readBytes())?.let { bmp ->
                val img = bmp.asImageBitmap()
                synchronized(cacheLock) {
                    failedKeys.remove(src)
                    memoryCache.put(src, img)
                }
                return@withContext img
            }
        }

        val rawBytes = runCatching { fetchRawBytes(src) }.getOrNull()
        val decoded = rawBytes?.let { decodeScaledBitmap(it) }
        if (decoded == null) {
            synchronized(cacheLock) { failedKeys.add(src) }
            return@withContext null
        }

        // Persist compact 96x96 PNG to disk so future launches load instantaneously offline.
        runCatching {
            cacheFile.parentFile?.mkdirs()
            val tmp = File.createTempFile("logo-", ".png.tmp", cacheFile.parentFile)
            try {
                tmp.outputStream().use { out ->
                    decoded.compress(Bitmap.CompressFormat.PNG, 95, out)
                }
                if (!tmp.renameTo(cacheFile)) {
                    tmp.copyTo(cacheFile, overwrite = true)
                    tmp.delete()
                }
            } catch (_: Exception) {
                tmp.delete()
            }
        }

        val img = decoded.asImageBitmap()
        synchronized(cacheLock) {
            failedKeys.remove(src)
            memoryCache.put(src, img)
        }
        img
    }

    private fun cacheFileFor(appContext: Context, src: String): File {
        val dir = File(File(appContext.filesDir, "qzyrium"), "logos")
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(src.toByteArray(Charsets.UTF_8))
            .take(16)
            .joinToString("") { "%02x".format(it) }
        return File(dir, "$digest.png")
    }

    private fun fetchRawBytes(src: String): ByteArray? {
        if (src.startsWith("data:image/", ignoreCase = true)) {
            val commaIdx = src.indexOf("base64,", ignoreCase = true)
            if (commaIdx < 0) return null
            val b64 = src.substring(commaIdx + "base64,".length).filterNot { it.isWhitespace() }
            if (b64.length > MAX_DOWNLOAD_BYTES * 2) return null
            return runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull()
        }
        if (!src.startsWith("https://", ignoreCase = true) && !src.startsWith("http://", ignoreCase = true)) {
            return null
        }
        val uri = runCatching { URI(src) }.getOrNull() ?: return null
        val host = uri.host?.lowercase() ?: return null
        if (isBlockedHost(host)) return null

        val req = Request.Builder()
            .url(src)
            .header("User-Agent", "QzyriumClash/Android")
            .header("Accept", "image/*,*/*;q=0.8")
            .build()
        return logoHttpClient.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) return@use null
            val body = resp.body ?: return@use null
            if (body.contentLength() > MAX_DOWNLOAD_BYTES) return@use null
            val buf = ByteArray(16 * 1024)
            val out = ByteArrayOutputStream()
            var total = 0
            body.byteStream().use { input ->
                while (true) {
                    val n = input.read(buf)
                    if (n <= 0) break
                    total += n
                    if (total > MAX_DOWNLOAD_BYTES) return@use null
                    out.write(buf, 0, n)
                }
            }
            out.toByteArray()
        }
    }

    private fun isBlockedHost(host: String): Boolean {
        if (host == "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) return true
        val cleaned = host.trim('[', ']')
        val addr = runCatching { InetAddress.getByName(cleaned) }.getOrNull()
        return addr != null && (addr.isLoopbackAddress || addr.isAnyLocalAddress)
    }

    private fun decodeScaledBitmap(raw: ByteArray): Bitmap? {
        if (raw.isEmpty()) return null
        // Extract embedded PNG if the provider returned a Windows .ico favicon container.
        val bytes = extractEmbeddedPngFromIco(raw) ?: raw

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null

        var sample = 1
        while (bounds.outWidth / (sample * 2) >= MAX_DIM_PX && bounds.outHeight / (sample * 2) >= MAX_DIM_PX) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null
        val maxSide = max(decoded.width, decoded.height)
        if (maxSide <= MAX_DIM_PX) return decoded

        val scale = MAX_DIM_PX.toFloat() / maxSide.toFloat()
        val targetW = (decoded.width * scale).roundToInt().coerceAtLeast(1)
        val targetH = (decoded.height * scale).roundToInt().coerceAtLeast(1)
        val scaled = Bitmap.createScaledBitmap(decoded, targetW, targetH, true)
        if (scaled !== decoded) decoded.recycle()
        return scaled
    }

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
