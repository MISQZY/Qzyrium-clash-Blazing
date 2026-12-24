package com.qzyrium.vpn.core

import android.content.Context
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.qzyrium.vpn.NativeCore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import java.io.File
import java.util.concurrent.TimeUnit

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
    private const val MAX_DISK_FILES = 128
    private const val MAX_DISK_BYTES = 16L * 1024L * 1024L

    private val memoryCache = object : LruCache<String, ImageBitmap>(MAX_MEMORY_ITEMS) {}
    private val failedKeys = mutableSetOf<String>()
    private val inFlight = mutableMapOf<String, CompletableDeferred<ImageBitmap?>>()
    private val cacheLock = Any()
    @Volatile
    private var cachedProxyPort: Int = -1
    @Volatile
    private var cachedProxyClient: OkHttpClient? = null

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
            .dns(SafeImageLoader.safeDns)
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

    private suspend fun decodeOrDownload(
        appContext: Context,
        src: String,
        validProxyPort: Int?,
        failKey: String,
        forceRefresh: Boolean,
    ): ImageBitmap? {
        val cacheFile = cacheFileFor(appContext, src)
        if (!forceRefresh && cacheFile.isFile && cacheFile.length() in 1L..MAX_DOWNLOAD_BYTES.toLong()) {
            SafeImageLoader.decodeBoundedFileBitmap(
                file = cacheFile,
                maxEdgePx = MAX_DIM_PX,
                maxSourceDimPx = MAX_IMAGE_DIM_PX,
                maxSourcePixels = MAX_IMAGE_PIXELS,
            )?.let { bmp ->
                val img = bmp.asImageBitmap()
                synchronized(cacheLock) {
                    failedKeys.remove("direct:$src")
                    failedKeys.remove("proxy:$src")
                    memoryCache.put(src, img)
                }
                return img
            }
        }

        if (!forceRefresh && validProxyPort == null && src.startsWith("https://", ignoreCase = true) && NativeCore.isLoaded) {
            val logosDir = cacheFile.parentFile
            if (logosDir != null) {
                val nativePath = NativeCore.safeFetchProfileLogo(src, logosDir.absolutePath)
                if (!nativePath.isNullOrBlank()) {
                    val allowedDir = runCatching { logosDir.canonicalFile }.getOrNull()
                    val candidate = runCatching { File(nativePath).canonicalFile }.getOrNull()
                    val dirPrefix = allowedDir?.path?.trimEnd(File.separatorChar)?.plus(File.separatorChar)
                    if (dirPrefix != null && candidate != null && candidate.path.startsWith(dirPrefix) && candidate.isFile) {
                        val decodedNative = if (candidate.length() in 1L..MAX_DOWNLOAD_BYTES.toLong()) {
                            runCatching { candidate.readBytes() }.getOrNull()
                                ?.let { decodeScaledBitmap(it) }
                        } else {
                            null
                        }
                        if (decodedNative != null) {
                            runCatching {
                                FileIoUtils.writeAtomic(cacheFile, allowCopyFallback = true) { out ->
                                    decodedNative.compress(Bitmap.CompressFormat.PNG, 95, out)
                                }
                                if (candidate.canonicalPath != cacheFile.canonicalPath) {
                                    candidate.delete()
                                }
                                cacheFile.parentFile?.let { pruneDiskCache(it, cacheFile) }
                            }
                            val img = decodedNative.asImageBitmap()
                            synchronized(cacheLock) {
                                failedKeys.remove("direct:$src")
                                failedKeys.remove("proxy:$src")
                                memoryCache.put(src, img)
                            }
                            return img
                        } else if (candidate.canonicalPath != cacheFile.canonicalPath) {
                            runCatching { candidate.delete() }
                        }
                    }
                }
            }
        }

        val rawBytes = runCatchingCancellable { fetchRawBytes(src, validProxyPort) }.getOrNull()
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
            cacheFile.parentFile?.let { pruneDiskCache(it, cacheFile) }
        }

        val img = decoded.asImageBitmap()
        synchronized(cacheLock) {
            failedKeys.remove("direct:$src")
            failedKeys.remove("proxy:$src")
            memoryCache.put(src, img)
        }
        return img
    }

    private fun pruneDiskCache(logosDir: File, keepFile: File?) {
        val files = logosDir.listFiles { f -> f.isFile }
            ?.sortedBy { it.lastModified() }
            ?: return
        var count = files.size
        var totalBytes = files.sumOf { it.length() }
        val keepPath = keepFile?.let { runCatching { it.canonicalPath }.getOrNull() }
        for (file in files) {
            if (count <= MAX_DISK_FILES && totalBytes <= MAX_DISK_BYTES) break
            val curPath = runCatching { file.canonicalPath }.getOrNull()
            if (keepPath != null && curPath == keepPath) continue
            val len = file.length()
            if (file.delete()) {
                count--
                totalBytes -= len
            }
        }
    }

    private fun cacheFileFor(appContext: Context, src: String): File {
        val dir = File(File(appContext.filesDir, "qzyrium"), "logos")
        return File(dir, "${SafeImageLoader.sha256CacheKey(src)}.png")
    }

    private suspend fun fetchRawBytes(src: String, proxyPort: Int?): ByteArray? {
        if (src.startsWith("data:image/", ignoreCase = true)) {
            return SafeImageLoader.decodeBase64DataImage(src, MAX_DOWNLOAD_BYTES)
        }
        if (!src.startsWith("https://", ignoreCase = true)) {
            return null
        }
        // Try direct first; NEVER fall back to VPN proxy if direct fetch was rejected by SSRF/policy.
        return when (
            val direct = SafeImageLoader.fetchHttpsResult(
                client = logoHttpClient,
                initialUrl = src,
                maxBytes = MAX_DOWNLOAD_BYTES,
                checkDnsLocally = true,
                acceptHeader = "image/*,*/*;q=0.8",
            )
        ) {
            is SafeFetchResult.Ok -> direct.bytes
            is SafeFetchResult.BlockedByPolicy -> null
            is SafeFetchResult.NetworkError -> {
                if (proxyPort == null) return null
                when (
                    val viaProxy = SafeImageLoader.fetchHttpsResult(
                        client = proxiedHttpClient(proxyPort),
                        initialUrl = src,
                        maxBytes = MAX_DOWNLOAD_BYTES,
                        checkDnsLocally = false,
                        acceptHeader = "image/*,*/*;q=0.8",
                    )
                ) {
                    is SafeFetchResult.Ok -> viaProxy.bytes
                    is SafeFetchResult.BlockedByPolicy, is SafeFetchResult.NetworkError -> null
                }
            }
        }
    }

    private fun decodeScaledBitmap(raw: ByteArray): Bitmap? {
        if (raw.isEmpty()) return null
        // Extract embedded PNG if the provider returned a Windows .ico favicon container.
        val bytes = extractEmbeddedPngFromIco(raw) ?: raw
        return SafeImageLoader.decodeBoundedBitmap(
            bytes = bytes,
            maxEdgePx = MAX_DIM_PX,
            maxSourceDimPx = MAX_IMAGE_DIM_PX,
            maxSourcePixels = MAX_IMAGE_PIXELS,
        )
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
