package com.qzyrium.vpn.core

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.LruCache
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.qzyrium.vpn.NativeCore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.nio.ByteBuffer
import java.util.UUID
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
    private const val MAX_IMAGE_PIXELS = 32_000_000L
    private const val MAX_REMOTE_CACHE_FILES = 16
    private const val MAX_REMOTE_CACHE_BYTES = 32L * 1024L * 1024L
    private const val MAX_OUTPUT_EDGE_PX = 1280
    private const val PREVIEW_MAX_EDGE_PX = 960
    private const val SOFTWARE_BLUR_EDGE_PX = 320

    private val rawMemoryCache = object : LruCache<String, ImageBitmap>(1) {}
    private val blurredMemoryCache = object : LruCache<String, ImageBitmap>(3) {}
    private val failedRemoteKeys = mutableSetOf<String>()
    private val inFlight = mutableMapOf<String, CompletableDeferred<ImageBitmap?>>()
    private val cacheLock = Any()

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
        baseClient.newBuilder().dns(SafeImageLoader.safeDns).build()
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
        runCatchingCancellable {
            val appCtx = context.applicationContext
            var srcW = 0
            var srcH = 0
            val bitmap = decodeUriBoundedSafe(appCtx, uri, PREVIEW_MAX_EDGE_PX) { w, h ->
                srcW = w
                srcH = h
            } ?: error("Unsupported or corrupt image format")
            PreparedBackgroundCrop(
                sourceUri = uri.toString(),
                previewBitmap = bitmap.asImageBitmap(),
                sourceWidth = if (srcW > 0) srcW else bitmap.width,
                sourceHeight = if (srcH > 0) srcH else bitmap.height,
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
        runCatchingCancellable {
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
            val keepAlpha = cropped.hasAlpha()
            val ext = if (keepAlpha) "png" else "jpg"
            val dest = File(
                dir,
                "custom_bg_${System.currentTimeMillis()}_${UUID.randomUUID().toString().take(8)}.$ext",
            )
            // Write the new wallpaper atomically FIRST so an I/O error never leaves the user with no wallpaper.
            try {
                FileIoUtils.writeAtomic(dest, allowCopyFallback = true) { out ->
                    val ok = if (keepAlpha) {
                        cropped.compress(Bitmap.CompressFormat.PNG, 92, out)
                    } else {
                        cropped.compress(Bitmap.CompressFormat.JPEG, 92, out)
                    }
                    if (!ok) error("Failed to encode background image")
                }
            } catch (t: Throwable) {
                cropped.recycle()
                throw t
            }
            // Only remove older custom wallpaper files after the new file is safely persisted.
            dir.listFiles()?.forEach { f ->
                if (f.name.startsWith("custom_bg") && f.name != dest.name) {
                    runCatching { f.delete() }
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
        val appContext = context.applicationContext
        val clampedBlur = blurPx.coerceIn(0, MAX_BACKGROUND_BLUR)
        val needSoftwareBlur = clampedBlur > 0 && Build.VERSION.SDK_INT < Build.VERSION_CODES.S

        if (needSoftwareBlur) {
            val blurredKey = "$src#$clampedBlur"
            synchronized(cacheLock) {
                blurredMemoryCache.get(blurredKey)?.let { return@withContext it }
            }
            // Fast path on API < 31: if the wallpaper file is already on disk, decode directly
            // at 320px software-blur scale without decoding or caching a full-res 1280px raw bitmap.
            val directSoftwareSource = decodeSoftwareSource(appContext, src)
            if (directSoftwareSource != null) {
                val blurred = fastDownscaledBlur(directSoftwareSource, clampedBlur)
                if (blurred !== directSoftwareSource) directSoftwareSource.recycle()
                val result = blurred.asImageBitmap()
                synchronized(cacheLock) {
                    blurredMemoryCache.put(blurredKey, result)
                }
                return@withContext result
            }
        }

        val rawBitmap = loadRawBitmap(appContext, src, proxyPort)
            ?: return@withContext null
        if (!needSoftwareBlur) return@withContext rawBitmap

        // Pre-bake a fast 1/4-scale 3-pass box blur in memory for API 24–30 devices (remote just cached).
        val blurredKey = "$src#$clampedBlur"
        synchronized(cacheLock) {
            blurredMemoryCache.get(blurredKey)?.let { return@withContext it }
        }
        val softwareSource = decodeSoftwareSource(appContext, src) ?: return@withContext rawBitmap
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
                loadLocalFileBitmap(appContext, src)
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

    private fun loadLocalFileBitmap(appContext: Context, path: String): ImageBitmap? {
        val file = resolveConfinedBackgroundFile(appContext, path) ?: return null
        val bmp = decodeFileBounded(file, MAX_OUTPUT_EDGE_PX) ?: return null
        val img = bmp.asImageBitmap()
        synchronized(cacheLock) { rawMemoryCache.put(path, img) }
        return img
    }

    private suspend fun loadRemoteBitmap(
        appContext: Context,
        src: String,
        proxyPort: Int?,
        failKey: String,
    ): ImageBitmap? {
        val cacheFile = remoteCacheFileFor(appContext, src)
        if (cacheFile.isFile && cacheFile.length() > 0L) {
            val bmp = decodeFileBounded(cacheFile, MAX_OUTPUT_EDGE_PX)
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

        if (src.startsWith("https://", ignoreCase = true) && NativeCore.isLoaded) {
            val dir = backgroundsDir(appContext)
            val proxyUrl = proxyPort?.let { "http://127.0.0.1:$it" }.orEmpty()
            val nativePath = NativeCore.safeDownloadAndSanitizeBackground(src, dir.absolutePath, proxyUrl)
            val nativeFile = nativePath?.let { resolveConfinedBackgroundFile(appContext, it) }
            val nativeBmp = nativeFile?.let { decodeFileBounded(it, MAX_OUTPUT_EDGE_PX) }
            if (nativeBmp != null) {
                runCatching {
                    if (nativeFile.canonicalPath != cacheFile.canonicalPath) {
                        cacheFile.parentFile?.mkdirs()
                        FileIoUtils.writeAtomic(cacheFile, allowCopyFallback = true) { out ->
                            nativeBmp.compress(Bitmap.CompressFormat.PNG, 90, out)
                        }
                        nativeFile.delete()
                    }
                    pruneRemoteCache(backgroundsDir(appContext), keep = cacheFile)
                }
                val img = nativeBmp.asImageBitmap()
                synchronized(cacheLock) {
                    failedRemoteKeys.remove("direct:$src")
                    failedRemoteKeys.remove("proxy:$src")
                    rawMemoryCache.put(src, img)
                }
                return img
            }
            if (nativeFile != null && nativeFile.name.startsWith("bg-url-") && nativeFile.canonicalPath != cacheFile.canonicalPath) {
                runCatching { nativeFile.delete() }
            }
        }

        val rawBytes = runCatchingCancellable { fetchRemoteBytes(src, proxyPort) }.getOrNull()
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
            pruneRemoteCache(backgroundsDir(appContext), keep = cacheFile)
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
            remoteCacheFileFor(appContext, src).takeIf { it.isFile }
        } else {
            resolveConfinedBackgroundFile(appContext, src)
        } ?: return null
        return decodeFileBounded(file, SOFTWARE_BLUR_EDGE_PX)
    }

    private fun decodeFileBounded(file: File, maxEdge: Int): Bitmap? {
        if (!file.isFile) return null
        val len = file.length()
        if (len <= 0L || len > MAX_INPUT_BYTES) return null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val decoded = runCatching {
                decodeWithImageDecoder(
                    source = ImageDecoder.createSource(file),
                    maxEdge = maxEdge,
                )
            }.getOrNull()
            if (decoded != null) return decoded
        }
        return SafeImageLoader.decodeBoundedFileBitmap(
            file = file,
            maxEdgePx = maxEdge,
            maxSourceDimPx = MAX_IMAGE_DIM_PX,
            maxSourcePixels = MAX_IMAGE_PIXELS,
        )
    }

    private fun pruneRemoteCache(dir: File, keep: File? = null) {
        val remoteFiles = dir.listFiles { f ->
            f.isFile &&
                (f.name.startsWith("remote_") || f.name.startsWith("bg-url-")) &&
                f.name.endsWith(".png")
        }?.sortedByDescending { it.lastModified() } ?: return
        var keptCount = 0
        var keptBytes = 0L
        val keepPath = keep?.let { runCatching { it.canonicalPath }.getOrNull() }
        for (file in remoteFiles) {
            val isKeep = keepPath != null && runCatching { file.canonicalPath }.getOrNull() == keepPath
            val size = file.length().coerceAtLeast(0L)
            if (isKeep || (keptCount < MAX_REMOTE_CACHE_FILES && keptBytes + size <= MAX_REMOTE_CACHE_BYTES)) {
                keptCount++
                keptBytes += size
            } else {
                runCatching { file.delete() }
            }
        }
    }

    internal fun backgroundsDir(appContext: Context): File =
        File(File(appContext.filesDir, "qzyrium"), "backgrounds")

    internal fun resolveConfinedBackgroundFile(appContext: Context, path: String?): File? {
        val trimmed = path?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val allowedDir = runCatching { backgroundsDir(appContext.applicationContext).canonicalFile }.getOrNull()
            ?: return null
        val candidate = runCatching { File(trimmed).canonicalFile }.getOrNull() ?: return null
        val dirPrefix = allowedDir.path.trimEnd(File.separatorChar) + File.separatorChar
        if (!candidate.path.startsWith(dirPrefix)) return null
        return candidate.takeIf { it.isFile }
    }

    private fun remoteCacheFileFor(appContext: Context, src: String): File =
        File(backgroundsDir(appContext), "remote_${SafeImageLoader.sha256CacheKey(src)}.png")

    private fun readBoundedUriBytes(appContext: Context, uri: Uri): ByteArray {
        val stream = appContext.contentResolver.openInputStream(uri)
            ?: error("Unable to open selected image")
        return stream.use { input ->
            FileIoUtils.readBytesBounded(
                input = input,
                maxBytes = MAX_INPUT_BYTES.toLong(),
                limitErrorMessage = { "Image exceeds 15 MiB size limit" },
            )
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
        onSourceSize: ((width: Int, height: Int) -> Unit)? = null,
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
            var total = 0
            while (total < buf.size) {
                val n = input.read(buf, total, buf.size - total)
                if (n < 0) break
                total += n
            }
            if (total > 0) buf.copyOf(total) else ByteArray(0)
        } ?: error("Unable to open selected image")
        rejectMarkupPayload(head)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && declaredLen >= 0L) {
            val decoded = decodeWithImageDecoder(
                source = ImageDecoder.createSource(appContext.contentResolver, uri),
                maxEdge = maxEdge,
                onSourceSize = onSourceSize,
            )
            if (decoded != null) return decoded
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && declaredLen < 0L) {
            val tmpDir = File(appContext.cacheDir, "bg_stage").apply { mkdirs() }
            val tmpFile = File.createTempFile("bg-", ".img", tmpDir)
            try {
                val stream = appContext.contentResolver.openInputStream(uri)
                    ?: error("Unable to open selected image")
                stream.use { input ->
                    tmpFile.outputStream().use { out ->
                        FileIoUtils.copyBounded(
                            input = input,
                            output = out,
                            maxBytes = MAX_INPUT_BYTES.toLong(),
                            limitErrorMessage = { "Image exceeds 15 MiB size limit" },
                        )
                        out.flush()
                    }
                }
                val decoded = decodeWithImageDecoder(
                    source = ImageDecoder.createSource(tmpFile),
                    maxEdge = maxEdge,
                    onSourceSize = onSourceSize,
                )
                if (decoded != null) return decoded
                return SafeImageLoader.decodeBoundedFileBitmap(
                    file = tmpFile,
                    maxEdgePx = maxEdge,
                    maxSourceDimPx = MAX_IMAGE_DIM_PX,
                    maxSourcePixels = MAX_IMAGE_PIXELS,
                )
            } finally {
                runCatching { tmpFile.delete() }
            }
        }

        val rawBytes = readBoundedUriBytes(appContext, uri)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val decoded = decodeWithImageDecoder(
                source = ImageDecoder.createSource(ByteBuffer.wrap(rawBytes)),
                maxEdge = maxEdge,
                onSourceSize = onSourceSize,
            )
            if (decoded != null) return decoded
        }
        if (onSourceSize != null) {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, bounds)
            if (bounds.outWidth > 0 && bounds.outHeight > 0) {
                onSourceSize(bounds.outWidth, bounds.outHeight)
            }
        }
        return decodeBitmapBytesBounded(rawBytes, maxEdge)
    }

    @RequiresApi(Build.VERSION_CODES.P)
    private fun decodeWithImageDecoder(
        source: ImageDecoder.Source,
        maxEdge: Int,
        onSourceSize: ((width: Int, height: Int) -> Unit)? = null,
    ): Bitmap? {
        var dimensionsExceeded = false
        val decoded = runCatching {
            ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val w = info.size.width
                val h = info.size.height
                if (w > MAX_IMAGE_DIM_PX || h > MAX_IMAGE_DIM_PX ||
                    w.toLong() * h.toLong() > MAX_IMAGE_PIXELS
                ) {
                    dimensionsExceeded = true
                    error("Image dimensions exceed limit")
                }
                if (w > 0 && h > 0) {
                    onSourceSize?.invoke(w, h)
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
        if (dimensionsExceeded) {
            error("Image dimensions exceed limit")
        }
        return decoded
    }

    private fun decodeBitmapBytesBounded(bytes: ByteArray, maxEdge: Int): Bitmap? =
        SafeImageLoader.decodeBoundedBitmap(
            bytes = bytes,
            maxEdgePx = maxEdge,
            maxSourceDimPx = MAX_IMAGE_DIM_PX,
            maxSourcePixels = MAX_IMAGE_PIXELS,
        )

    private suspend fun fetchRemoteBytes(src: String, proxyPort: Int?): ByteArray? {
        if (src.startsWith("data:image/", ignoreCase = true)) {
            return SafeImageLoader.decodeBase64DataImage(src, MAX_REMOTE_BYTES)
        }
        if (!src.startsWith("https://", ignoreCase = true)) return null
        return when (
            val direct = SafeImageLoader.fetchHttpsResult(
                client = directClient,
                initialUrl = src,
                maxBytes = MAX_REMOTE_BYTES,
                checkDnsLocally = true,
            )
        ) {
            is SafeFetchResult.Ok -> direct.bytes
            is SafeFetchResult.BlockedByPolicy -> null // NEVER fall back to VPN proxy on SSRF/policy rejection
            is SafeFetchResult.NetworkError -> {
                if (proxyPort == null) return null
                val proxied = NetworkClients.withLocalProxy(baseClient, proxyPort)
                when (
                    val viaProxy = SafeImageLoader.fetchHttpsResult(
                        client = proxied,
                        initialUrl = src,
                        maxBytes = MAX_REMOTE_BYTES,
                        checkDnsLocally = false,
                    )
                ) {
                    is SafeFetchResult.Ok -> viaProxy.bytes
                    is SafeFetchResult.BlockedByPolicy, is SafeFetchResult.NetworkError -> null
                }
            }
        }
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
            var sa = 0; var sr = 0; var sg = 0; var sb = 0
            for (i in -r..r) {
                val p = src[row + i.coerceIn(0, w - 1)]
                sa += (p ushr 24) and 0xFF
                sr += (p ushr 16) and 0xFF
                sg += (p ushr 8) and 0xFF
                sb += p and 0xFF
            }
            for (x in 0 until w) {
                dst[row + x] = (((sa * invDiv) ushr 16) shl 24) or
                    (((sr * invDiv) ushr 16) shl 16) or
                    (((sg * invDiv) ushr 16) shl 8) or
                    ((sb * invDiv) ushr 16)
                val outIdx = (x - r).coerceIn(0, w - 1)
                val inIdx = (x + r + 1).coerceIn(0, w - 1)
                val pOut = src[row + outIdx]
                val pIn = src[row + inIdx]
                sa += ((pIn ushr 24) and 0xFF) - ((pOut ushr 24) and 0xFF)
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
            var sa = 0; var sr = 0; var sg = 0; var sb = 0
            for (i in -r..r) {
                val p = src[i.coerceIn(0, h - 1) * w + x]
                sa += (p ushr 24) and 0xFF
                sr += (p ushr 16) and 0xFF
                sg += (p ushr 8) and 0xFF
                sb += p and 0xFF
            }
            for (y in 0 until h) {
                dst[y * w + x] = (((sa * invDiv) ushr 16) shl 24) or
                    (((sr * invDiv) ushr 16) shl 16) or
                    (((sg * invDiv) ushr 16) shl 8) or
                    ((sb * invDiv) ushr 16)
                val outY = (y - r).coerceIn(0, h - 1)
                val inY = (y + r + 1).coerceIn(0, h - 1)
                val pOut = src[outY * w + x]
                val pIn = src[inY * w + x]
                sa += ((pIn ushr 24) and 0xFF) - ((pOut ushr 24) and 0xFF)
                sr += ((pIn ushr 16) and 0xFF) - ((pOut ushr 16) and 0xFF)
                sg += ((pIn ushr 8) and 0xFF) - ((pOut ushr 8) and 0xFF)
                sb += (pIn and 0xFF) - (pOut and 0xFF)
            }
        }
    }
}
