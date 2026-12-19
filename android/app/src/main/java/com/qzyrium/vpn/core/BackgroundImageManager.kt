package com.qzyrium.vpn.core

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.Base64
import android.util.LruCache
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Dns
import okhttp3.Request
import java.io.File
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.InetAddress
import java.net.URI
import java.net.UnknownHostException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

const val MAX_BACKGROUND_BLUR: Int = 40

@Immutable
data class NormalizedCropRect(
    val x: Float = 0f,
    val y: Float = 0f,
    val width: Float = 1f,
    val height: Float = 1f,
)

@Immutable
data class PreparedBackgroundCrop(
    val sourceUri: String,
    val previewBitmap: ImageBitmap,
    val sourceWidth: Int,
    val sourceHeight: Int,
)

/**
 * Safe, flicker-free wallpaper & background manager for Android (mirrors `qzyrium-core::background`).
 * - Bounded decoding (<= 15 MiB, <= 1920px longest edge) with SVG/HTML rejection.
 * - Interactive crop staging & atomic PNG persistence under `filesDir/qzyrium/backgrounds/`.
 * - Remote `profile-background` SSRF-guarded fetch & disk cache.
 * - Single-flight RAM cache (`LruCache`) + fast 3-pass box blur fallback for API < 31 (API 31+ uses GPU `Modifier.blur`).
 */
object BackgroundImageManager {
    private const val MAX_INPUT_BYTES = 15 * 1024 * 1024 // 15 MiB
    private const val MAX_REMOTE_BYTES = 10 * 1024 * 1024 // 10 MiB
    private const val MAX_IMAGE_DIM_PX = 8192
    private const val MAX_OUTPUT_EDGE_PX = 1280
    private const val PREVIEW_MAX_EDGE_PX = 960
    private const val SOFTWARE_BLUR_EDGE_PX = 320
    private const val MAX_REDIRECTS = 3

    private val rawMemoryCache = object : LruCache<String, ImageBitmap>(4) {}
    private val blurredMemoryCache = object : LruCache<String, ImageBitmap>(6) {}
    private val failedRemoteKeys = mutableSetOf<String>()
    private val inFlight = mutableMapOf<String, CompletableDeferred<ImageBitmap?>>()
    private val cacheLock = Any()

    private val safeDns = object : Dns {
        override fun lookup(hostname: String): List<InetAddress> {
            val lower = hostname.lowercase()
            if (lower == "localhost" || lower.endsWith(".localhost") || lower.endsWith(".local")) {
                throw UnknownHostException("Blocked host: $hostname")
            }
            val addrs = InetAddress.getAllByName(hostname).toList()
            if (addrs.isEmpty() || addrs.any { isBlockedAddress(it) }) {
                throw UnknownHostException("Blocked resolved address for $hostname")
            }
            return addrs
        }
    }

    private val baseClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(15, TimeUnit.SECONDS)
            .callTimeout(20, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }

    private val directClient by lazy {
        baseClient.newBuilder().dns(safeDns).build()
    }

    fun peekRaw(source: String?): ImageBitmap? {
        val key = source?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        return synchronized(cacheLock) { rawMemoryCache.get(key) }
    }

    fun peekBlurred(source: String?, blurPx: Int): ImageBitmap? {
        val key = source?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val clamped = blurPx.coerceIn(0, MAX_BACKGROUND_BLUR)
        if (clamped == 0 || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            return peekRaw(key)
        }
        return synchronized(cacheLock) { blurredMemoryCache.get("$key#$clamped") }
    }

    fun clearMemory() {
        synchronized(cacheLock) {
            rawMemoryCache.evictAll()
            blurredMemoryCache.evictAll()
            failedRemoteKeys.clear()
        }
    }

    fun deleteCustomBackgroundFiles(context: Context) {
        val dir = backgroundsDir(context.applicationContext)
        dir.listFiles()?.forEach { file ->
            if (file.name.startsWith("custom_bg")) {
                runCatching { file.delete() }
            }
        }
        synchronized(cacheLock) {
            rawMemoryCache.evictAll()
            blurredMemoryCache.evictAll()
        }
    }

    /**
     * Decode a user-picked image URI into a bounded preview bitmap for the interactive crop modal.
     * On API 28+, validates the 512-byte magic header without buffering up to 15 MiB into RAM.
     */
    suspend fun prepareCropFromUri(
        context: Context,
        uri: Uri,
    ): Result<PreparedBackgroundCrop> = withContext(Dispatchers.IO) {
        runCatching {
            val appCtx = context.applicationContext
            val bitmap = decodeUriBoundedSafe(appCtx, uri, PREVIEW_MAX_EDGE_PX)
                ?: error("Unsupported or corrupt image format")
            PreparedBackgroundCrop(
                sourceUri = uri.toString(),
                previewBitmap = bitmap.asImageBitmap(),
                sourceWidth = bitmap.width,
                sourceHeight = bitmap.height,
            )
        }
    }

    /**
     * Crop the chosen image URI using [crop], downscale to <= 1280px, save atomically to internal storage
     * (JPEG 92% for opaque photos = ~10x faster encode & ~15x smaller file; PNG only when transparent),
     * and prime the in-memory cache so the wallpaper updates immediately without flicker.
     */
    suspend fun applyCropAndSave(
        context: Context,
        sourceUri: String,
        crop: NormalizedCropRect,
    ): Result<String> = withContext(Dispatchers.IO) {
        runCatching {
            val appCtx = context.applicationContext
            val uri = Uri.parse(sourceUri)
            val full = decodeUriBoundedSafe(appCtx, uri, MAX_OUTPUT_EDGE_PX)
                ?: error("Unsupported or corrupt image format")

            val w = full.width
            val h = full.height
            val cx = (crop.x.coerceIn(0f, 0.95f) * w).roundToInt().coerceIn(0, max(0, w - 1))
            val cy = (crop.y.coerceIn(0f, 0.95f) * h).roundToInt().coerceIn(0, max(0, h - 1))
            val cw = (crop.width.coerceIn(0.05f, 1f) * w).roundToInt().coerceIn(1, w - cx)
            val ch = (crop.height.coerceIn(0.05f, 1f) * h).roundToInt().coerceIn(1, h - cy)

            val cropped = if (cx == 0 && cy == 0 && cw == w && ch == h) {
                full
            } else {
                Bitmap.createBitmap(full, cx, cy, cw, ch).also {
                    if (it !== full) full.recycle()
                }
            }

            val dir = backgroundsDir(appCtx)
            dir.mkdirs()
            // Remove older custom wallpaper files to prevent storage bloat.
            dir.listFiles()?.forEach { f ->
                if (f.name.startsWith("custom_bg")) runCatching { f.delete() }
            }
            val keepAlpha = cropped.hasAlpha()
            val ext = if (keepAlpha) "png" else "jpg"
            val dest = File(dir, "custom_bg_${System.currentTimeMillis()}.$ext")
            FileIoUtils.writeAtomic(dest, allowCopyFallback = true) { out ->
                if (keepAlpha) {
                    cropped.compress(Bitmap.CompressFormat.PNG, 92, out)
                } else {
                    cropped.compress(Bitmap.CompressFormat.JPEG, 92, out)
                }
            }
            val savedPath = dest.absolutePath
            val imgBitmap = cropped.asImageBitmap()
            synchronized(cacheLock) {
                rawMemoryCache.evictAll()
                blurredMemoryCache.evictAll()
                rawMemoryCache.put(savedPath, imgBitmap)
            }
            savedPath
        }
    }

    /**
     * Load either a local custom wallpaper path or a remote `profile-background` URL/data URI,
     * applying fast cached software blur only when API < 31 and [blurPx] > 0.
     */
    suspend fun loadBackground(
        context: Context,
        source: String?,
        blurPx: Int,
        proxyPort: Int? = null,
    ): ImageBitmap? = withContext(Dispatchers.IO) {
        val src = source?.trim()?.takeIf { it.isNotEmpty() } ?: return@withContext null
        val clampedBlur = blurPx.coerceIn(0, MAX_BACKGROUND_BLUR)
        val needSoftwareBlur = clampedBlur > 0 && Build.VERSION.SDK_INT < Build.VERSION_CODES.S

        if (needSoftwareBlur) {
            synchronized(cacheLock) {
                blurredMemoryCache.get("$src#$clampedBlur")?.let { return@withContext it }
            }
        }

        val rawBitmap = loadRawBitmap(context.applicationContext, src, proxyPort)
            ?: return@withContext null
        if (!needSoftwareBlur) return@withContext rawBitmap

        // Pre-bake a fast 1/4-scale 3-pass box blur in memory for API 24–30 devices.
        val blurredKey = "$src#$clampedBlur"
        synchronized(cacheLock) {
            blurredMemoryCache.get(blurredKey)?.let { return@withContext it }
        }
        val softwareSource = decodeSoftwareSource(context.applicationContext, src) ?: return@withContext rawBitmap
        val blurred = fastDownscaledBlur(softwareSource, clampedBlur)
        if (blurred !== softwareSource) softwareSource.recycle()
        val result = blurred.asImageBitmap()
        synchronized(cacheLock) {
            blurredMemoryCache.put(blurredKey, result)
        }
        result
    }

    private suspend fun loadRawBitmap(
        appContext: Context,
        src: String,
        proxyPort: Int?,
    ): ImageBitmap? {
        val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }
        val isRemote = src.startsWith("https://", ignoreCase = true) ||
            src.startsWith("data:image/", ignoreCase = true)
        val failKey = if (validProxyPort != null) "proxy:$src" else "direct:$src"
        val flightKey = if (isRemote) failKey else "file:$src"

        var ownDeferred: CompletableDeferred<ImageBitmap?>? = null
        val existing: CompletableDeferred<ImageBitmap?>? = synchronized(cacheLock) {
            rawMemoryCache.get(src)?.let { return it }
            if (isRemote && failKey in failedRemoteKeys) return null
            inFlight[flightKey] ?: CompletableDeferred<ImageBitmap?>().also {
                inFlight[flightKey] = it
                ownDeferred = it
            }.let { null }
        }
        if (existing != null) return existing.await()

        val deferred = ownDeferred!!
        return try {
            val loaded = if (isRemote) {
                loadRemoteBitmap(appContext, src, validProxyPort, failKey)
            } else {
                loadLocalFileBitmap(src)
            }
            deferred.complete(loaded)
            loaded
        } catch (t: Throwable) {
            deferred.complete(null)
            throw t
        } finally {
            synchronized(cacheLock) {
                if (inFlight[flightKey] === deferred) inFlight.remove(flightKey)
            }
        }
    }

    private fun loadLocalFileBitmap(path: String): ImageBitmap? {
        val file = File(path)
        if (!file.isFile || file.length() <= 0L || file.length() > MAX_INPUT_BYTES) return null
        val bytes = runCatching { file.readBytes() }.getOrNull() ?: return null
        val bmp = decodeBitmapBytesBounded(bytes, MAX_OUTPUT_EDGE_PX) ?: return null
        val img = bmp.asImageBitmap()
        synchronized(cacheLock) { rawMemoryCache.put(path, img) }
        return img
    }

    private fun loadRemoteBitmap(
        appContext: Context,
        src: String,
        proxyPort: Int?,
        failKey: String,
    ): ImageBitmap? {
        val cacheFile = remoteCacheFileFor(appContext, src)
        if (cacheFile.isFile && cacheFile.length() > 0L) {
            val bytes = runCatching { cacheFile.readBytes() }.getOrNull()
            val bmp = bytes?.let { decodeBitmapBytesBounded(it, MAX_OUTPUT_EDGE_PX) }
            if (bmp != null) {
                val img = bmp.asImageBitmap()
                synchronized(cacheLock) {
                    failedRemoteKeys.remove("direct:$src")
                    failedRemoteKeys.remove("proxy:$src")
                    rawMemoryCache.put(src, img)
                }
                return img
            }
        }

        val rawBytes = runCatching { fetchRemoteBytes(src, proxyPort) }.getOrNull()
        if (rawBytes == null || isMarkupPayload(rawBytes)) {
            synchronized(cacheLock) { failedRemoteKeys.add(failKey) }
            return null
        }
        val bmp = decodeBitmapBytesBounded(rawBytes, MAX_OUTPUT_EDGE_PX)
        if (bmp == null) {
            synchronized(cacheLock) { failedRemoteKeys.add(failKey) }
            return null
        }
        runCatching {
            cacheFile.parentFile?.mkdirs()
            FileIoUtils.writeAtomic(cacheFile, allowCopyFallback = true) { out ->
                bmp.compress(Bitmap.CompressFormat.PNG, 90, out)
            }
        }
        val img = bmp.asImageBitmap()
        synchronized(cacheLock) {
            failedRemoteKeys.remove("direct:$src")
            failedRemoteKeys.remove("proxy:$src")
            rawMemoryCache.put(src, img)
        }
        return img
    }

    private fun decodeSoftwareSource(appContext: Context, src: String): Bitmap? {
        val file = if (src.startsWith("https://", ignoreCase = true) || src.startsWith("data:image/", ignoreCase = true)) {
            remoteCacheFileFor(appContext, src)
        } else {
            File(src)
        }
        if (!file.isFile || file.length() <= 0L) return null
        val bytes = runCatching { file.readBytes() }.getOrNull() ?: return null
        return decodeBitmapBytesBounded(bytes, SOFTWARE_BLUR_EDGE_PX)
    }

    private fun backgroundsDir(appContext: Context): File =
        File(File(appContext.filesDir, "qzyrium"), "backgrounds")

    private fun remoteCacheFileFor(appContext: Context, src: String): File {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest(src.toByteArray(Charsets.UTF_8))
            .take(16)
            .joinToString("") { "%02x".format(it) }
        return File(backgroundsDir(appContext), "remote_$digest.png")
    }

    private fun readBoundedUriBytes(appContext: Context, uri: Uri): ByteArray {
        val stream = appContext.contentResolver.openInputStream(uri)
            ?: error("Unable to open selected image")
        return stream.use { input ->
            FileIoUtils.readBytesBounded(input, MAX_INPUT_BYTES.toLong())
                ?: error("Image exceeds 15 MiB size limit")
        }
    }

    private fun isMarkupPayload(bytes: ByteArray): Boolean {
        val head = bytes.copyOfRange(0, min(bytes.size, 256))
            .toString(Charsets.UTF_8)
            .trimStart('\uFEFF', ' ', '\t', '\r', '\n')
            .lowercase()
        return head.startsWith("<svg") ||
            head.startsWith("<?xml") ||
            head.startsWith("<!doctype") ||
            head.startsWith("<html")
    }

    private fun rejectMarkupPayload(bytes: ByteArray) {
        if (isMarkupPayload(bytes)) {
            error("SVG and HTML files are not supported as background images")
        }
    }

    private fun decodeUriBoundedSafe(
        appContext: Context,
        uri: Uri,
        maxEdge: Int,
    ): Bitmap? {
        // Fast header-only magic check + file size check without buffering 15 MiB into RAM on API 28+.
        val declaredLen = runCatching {
            appContext.contentResolver.openAssetFileDescriptor(uri, "r")?.use { it.length }
        }.getOrNull() ?: -1L
        if (declaredLen > MAX_INPUT_BYTES) {
            error("Image exceeds 15 MiB size limit")
        }
        val head = appContext.contentResolver.openInputStream(uri)?.use { input ->
            val buf = ByteArray(512)
            val n = input.read(buf)
            if (n > 0) buf.copyOf(n) else ByteArray(0)
        } ?: error("Unable to open selected image")
        rejectMarkupPayload(head)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && declaredLen >= 0L) {
            val decoded = runCatching {
                val source = ImageDecoder.createSource(appContext.contentResolver, uri)
                ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val w = info.size.width
                    val h = info.size.height
                    if (w > MAX_IMAGE_DIM_PX || h > MAX_IMAGE_DIM_PX) {
                        error("Image dimensions exceed limit")
                    }
                    val longest = max(w, h)
                    if (longest > maxEdge) {
                        val scale = maxEdge.toFloat() / longest.toFloat()
                        decoder.setTargetSize(
                            max(1, (w * scale).roundToInt()),
                            max(1, (h * scale).roundToInt()),
                        )
                    }
                }
            }.getOrNull()
            if (decoded != null) return decoded
        }

        val rawBytes = readBoundedUriBytes(appContext, uri)
        return decodeBitmapBytesBounded(rawBytes, maxEdge)
    }

    private fun decodeBitmapBytesBounded(bytes: ByteArray, maxEdge: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val w = bounds.outWidth
        val h = bounds.outHeight
        if (w <= 0 || h <= 0 || w > MAX_IMAGE_DIM_PX || h > MAX_IMAGE_DIM_PX) return null

        var sample = 1
        while (max(w / sample, h / sample) > maxEdge * 2) {
            sample *= 2
        }
        val opts = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        val raw = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null
        val longest = max(raw.width, raw.height)
        if (longest <= maxEdge) return raw
        val scale = maxEdge.toFloat() / longest.toFloat()
        val scaled = Bitmap.createScaledBitmap(
            raw,
            max(1, (raw.width * scale).roundToInt()),
            max(1, (raw.height * scale).roundToInt()),
            true,
        )
        if (scaled !== raw) raw.recycle()
        return scaled
    }

    private fun fetchRemoteBytes(src: String, proxyPort: Int?): ByteArray? {
        if (src.startsWith("data:image/", ignoreCase = true)) {
            val comma = src.indexOf("base64,", ignoreCase = true)
            if (comma < 0) return null
            val b64 = src.substring(comma + "base64,".length).filterNot { it.isWhitespace() }
            if (b64.length > MAX_REMOTE_BYTES * 2) return null
            return runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull()
        }
        if (!src.startsWith("https://", ignoreCase = true)) return null
        val direct = runCatching { fetchHttpsSafe(directClient, src) }.getOrNull()
        if (direct != null) return direct
        if (proxyPort != null) {
            val proxied = NetworkClients.withLocalProxy(baseClient, proxyPort)
            return runCatching { fetchHttpsSafe(proxied, src) }.getOrNull()
        }
        return null
    }

    private fun fetchHttpsSafe(client: okhttp3.OkHttpClient, initialUrl: String): ByteArray? {
        var current = initialUrl
        for (hop in 0..MAX_REDIRECTS) {
            val uri = runCatching { URI(current) }.getOrNull() ?: return null
            if (!uri.scheme.equals("https", ignoreCase = true)) return null
            val host = uri.host?.lowercase() ?: return null
            if (host == "localhost" || host.endsWith(".localhost") || host.endsWith(".local")) return null

            val req = Request.Builder()
                .url(current)
                .header("User-Agent", "QzyriumClash/Android")
                .build()
            client.newCall(req).execute().use { resp ->
                if (resp.code in 300..399) {
                    val loc = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() } ?: return null
                    if (hop == MAX_REDIRECTS) return null
                    current = runCatching { uri.resolve(loc).toString() }.getOrNull() ?: return null
                    return@use
                }
                if (!resp.isSuccessful) return null
                val body = resp.body ?: return null
                if (body.contentLength() > MAX_REMOTE_BYTES) return null
                return FileIoUtils.readBytesBounded(body.byteStream(), MAX_REMOTE_BYTES.toLong())
            }
        }
        return null
    }

    private fun isBlockedAddress(addr: InetAddress): Boolean {
        if (addr.isAnyLocalAddress || addr.isLoopbackAddress || addr.isLinkLocalAddress ||
            addr.isSiteLocalAddress || addr.isMulticastAddress
        ) {
            return true
        }
        if (addr is Inet4Address) {
            val b = addr.address
            val a = b[0].toInt() and 0xFF
            val c = b[1].toInt() and 0xFF
            if (a == 100 && c in 64..127) return true // CGNAT
            if (a == 192 && c == 0) return true
        } else if (addr is Inet6Address) {
            val first = addr.address[0].toInt() and 0xFF
            if ((first and 0xFE) == 0xFC) return true // ULA fc00::/7
        }
        return false
    }

    /**
     * Fast 3-pass separable box blur for Android 7–11 (API 24–30) operating on a downscaled copy.
     */
    private fun fastDownscaledBlur(src: Bitmap, radiusPx: Int): Bitmap {
        val w = src.width
        val h = src.height
        val radius = max(1, (radiusPx / 2.2f).roundToInt()).coerceAtMost(min(w, h) / 2)
        if (radius < 1 || w < 4 || h < 4) return src
        val pixels = IntArray(w * h)
        src.getPixels(pixels, 0, w, 0, 0, w, h)
        val tmp = IntArray(w * h)
        repeat(3) {
            boxBlurHorizontal(pixels, tmp, w, h, radius)
            boxBlurVertical(tmp, pixels, w, h, radius)
        }
        val out = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        out.setPixels(pixels, 0, w, 0, 0, w, h)
        return out
    }

    private fun boxBlurHorizontal(src: IntArray, dst: IntArray, w: Int, h: Int, r: Int) {
        val div = r * 2 + 1
        val invDiv = ((1 shl 16) + div / 2) / div
        for (y in 0 until h) {
            val row = y * w
            var sr = 0; var sg = 0; var sb = 0
            for (i in -r..r) {
                val p = src[row + i.coerceIn(0, w - 1)]
                sr += (p ushr 16) and 0xFF
                sg += (p ushr 8) and 0xFF
                sb += p and 0xFF
            }
            for (x in 0 until w) {
                dst[row + x] = (0xFF shl 24) or
                    (((sr * invDiv) ushr 16) shl 16) or
                    (((sg * invDiv) ushr 16) shl 8) or
                    ((sb * invDiv) ushr 16)
                val outIdx = (x - r).coerceIn(0, w - 1)
                val inIdx = (x + r + 1).coerceIn(0, w - 1)
                val pOut = src[row + outIdx]
                val pIn = src[row + inIdx]
                sr += ((pIn ushr 16) and 0xFF) - ((pOut ushr 16) and 0xFF)
                sg += ((pIn ushr 8) and 0xFF) - ((pOut ushr 8) and 0xFF)
                sb += (pIn and 0xFF) - (pOut and 0xFF)
            }
        }
    }

    private fun boxBlurVertical(src: IntArray, dst: IntArray, w: Int, h: Int, r: Int) {
        val div = r * 2 + 1
        val invDiv = ((1 shl 16) + div / 2) / div
        for (x in 0 until w) {
            var sr = 0; var sg = 0; var sb = 0
            for (i in -r..r) {
                val p = src[i.coerceIn(0, h - 1) * w + x]
                sr += (p ushr 16) and 0xFF
                sg += (p ushr 8) and 0xFF
                sb += p and 0xFF
            }
            for (y in 0 until h) {
                dst[y * w + x] = (0xFF shl 24) or
                    (((sr * invDiv) ushr 16) shl 16) or
                    (((sg * invDiv) ushr 16) shl 8) or
                    ((sb * invDiv) ushr 16)
                val outY = (y - r).coerceIn(0, h - 1)
                val inY = (y + r + 1).coerceIn(0, h - 1)
                val pOut = src[outY * w + x]
                val pIn = src[inY * w + x]
                sr += ((pIn ushr 16) and 0xFF) - ((pOut ushr 16) and 0xFF)
                sg += ((pIn ushr 8) and 0xFF) - ((pOut ushr 8) and 0xFF)
                sb += (pIn and 0xFF) - (pOut and 0xFF)
            }
        }
    }
}
