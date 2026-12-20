package com.qzyrium.vpn.core

import com.qzyrium.vpn.NativeCore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import java.io.File
import java.util.concurrent.TimeUnit
import kotlin.coroutines.coroutineContext

enum class GeoDatabaseKind(
    val primaryFileName: String,
    val mirrorFileNames: List<String>,
    val defaultUrl: String,
    val displayName: String,
) {
    GEOIP(
        primaryFileName = "Country.mmdb",
        mirrorFileNames = listOf("country.mmdb"),
        defaultUrl = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
        displayName = "Country.mmdb",
    ),
    GEOIP_DAT(
        primaryFileName = "geoip.dat",
        mirrorFileNames = emptyList(),
        defaultUrl = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat",
        displayName = "geoip.dat",
    ),
    GEOSITE_DAT(
        primaryFileName = "geosite.dat",
        mirrorFileNames = emptyList(),
        defaultUrl = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat",
        displayName = "geosite.dat",
    ),
}

sealed class GeoUpdateResult {
    data class Success(
        val kind: GeoDatabaseKind,
        val bytesWritten: Long,
        val usedProxyFallback: Boolean = false,
    ) : GeoUpdateResult()

    data class BlockedByPolicy(
        val kind: GeoDatabaseKind,
        val reason: String,
    ) : GeoUpdateResult()

    data class Error(
        val kind: GeoDatabaseKind,
        val reason: String,
    ) : GeoUpdateResult()
}

/**
 * SSRF-guarded, atomic GeoIP / GeoSite database updater for Android
 * (`Country.mmdb` + `country.mmdb`, `geoip.dat`, `geosite.dat`), matching Desktop semantics.
 */
object GeoDatabaseUpdater {
    const val MAX_GEO_FILE_BYTES: Int = 80 * 1024 * 1024 // 80 MiB
    const val MIN_GEO_FILE_BYTES: Int = 16 * 1024 // 16 KiB
    const val MAX_REDIRECTS: Int = 8

    private val baseClient: OkHttpClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(90, TimeUnit.SECONDS)
            .callTimeout(120, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }

    private val directClient: OkHttpClient by lazy {
        baseClient.newBuilder()
            .dns(SafeImageLoader.safeDns)
            .build()
    }

    /**
     * Resolves an optional HTTPS mirror against [baseUrl]:
     * - Empty/blank mirror returns [baseUrl] unchanged.
     * - `{url}` template substitutes [baseUrl] in place (e.g. `https://mirror.example.com/?u={url}`).
     * - Prefix mirror prepends the normalized mirror base (e.g. `https://ghproxy.net/` -> `https://ghproxy.net/<baseUrl>`).
     *
     * Validates both the mirror and final URL with [SafeImageLoader.isValidHttpsExternalUrl] so
     * mirrors can never downgrade to `http://` or point to loopback/private/LAN addresses.
     */
    fun applyGeoMirror(baseUrl: String, mirror: String): Result<String> {
        val cleanBase = baseUrl.trim()
        if (!SafeImageLoader.isValidHttpsExternalUrl(cleanBase)) {
            return Result.failure(IllegalArgumentException("Blocked or invalid base URL"))
        }
        val cleanMirror = mirror.trim()
        if (cleanMirror.isEmpty()) {
            return Result.success(cleanBase)
        }
        val candidate = if (cleanMirror.contains("{url}")) {
            if (!cleanMirror.startsWith("https://", ignoreCase = true)) {
                return Result.failure(IllegalArgumentException("Mirror must use https://"))
            }
            cleanMirror.replace("{url}", cleanBase)
        } else {
            if (!SafeImageLoader.isValidHttpsExternalUrl(cleanMirror)) {
                return Result.failure(IllegalArgumentException("Blocked or invalid mirror URL"))
            }
            "${cleanMirror.trimEnd('/')}/$cleanBase"
        }
        if (!SafeImageLoader.isValidHttpsExternalUrl(candidate)) {
            return Result.failure(IllegalArgumentException("Blocked or invalid mirrored URL"))
        }
        return Result.success(candidate)
    }

    /**
     * Inspects current on-disk file sizes in bytes for every [GeoDatabaseKind] under [runDir]
     * (`0L` when a database is missing).
     */
    fun inspectGeoFileSizes(runDir: File): Map<GeoDatabaseKind, Long> =
        GeoDatabaseKind.entries.associateWith { kind ->
            val primary = File(runDir, kind.primaryFileName)
            if (primary.isFile) {
                primary.length().coerceAtLeast(0L)
            } else {
                kind.mirrorFileNames
                    .asSequence()
                    .map { File(runDir, it) }
                    .firstOrNull { it.isFile }
                    ?.length()
                    ?.coerceAtLeast(0L)
                    ?: 0L
            }
        }

    suspend fun update(
        kind: GeoDatabaseKind,
        runDir: File,
        mirror: String = "",
        proxyPort: Int? = null,
    ): GeoUpdateResult {
        if (NativeCore.isLoaded) {
            val validProxy = proxyPort?.takeIf { it in 1024..65535 }?.let { "http://127.0.0.1:$it" }.orEmpty()
            val nativeOutcome = withContext(Dispatchers.IO) {
                NativeCore.safeDownloadGeoFile(
                    fileName = kind.primaryFileName,
                    destDir = runDir.absolutePath,
                    mirrorPrefix = mirror,
                    fallbackProxy = validProxy,
                )
            }
            if (nativeOutcome != null) {
                return when {
                    nativeOutcome.ok -> GeoUpdateResult.Success(
                        kind = kind,
                        bytesWritten = nativeOutcome.bytes,
                        usedProxyFallback = nativeOutcome.usedProxy,
                    )
                    nativeOutcome.blocked -> GeoUpdateResult.BlockedByPolicy(
                        kind = kind,
                        reason = nativeOutcome.error?.takeIf { it.isNotBlank() } ?: "Blocked by security policy",
                    )
                    else -> GeoUpdateResult.Error(
                        kind = kind,
                        reason = nativeOutcome.error?.takeIf { it.isNotBlank() } ?: "Failed to update ${kind.displayName}",
                    )
                }
            }
        }
        return updateWithFetcher(
            kind = kind,
            runDir = runDir,
            mirror = mirror,
            proxyPort = proxyPort,
            fetcher = ::defaultFetchToFile,
        )
    }

    private suspend fun defaultFetchToFile(
        url: String,
        destFile: File,
        proxyPort: Int?,
    ): SafeFileFetchResult {
        val client = if (proxyPort != null) {
            NetworkClients.withLocalProxy(baseClient, proxyPort)
        } else {
            directClient
        }
        return SafeImageLoader.fetchHttpsToFile(
            client = client,
            initialUrl = url,
            destFile = destFile,
            maxBytes = MAX_GEO_FILE_BYTES.toLong(),
            checkDnsLocally = proxyPort == null,
            maxRedirects = MAX_REDIRECTS,
        )
    }

    internal suspend fun updateWithFetcher(
        kind: GeoDatabaseKind,
        runDir: File,
        mirror: String = "",
        proxyPort: Int? = null,
        fetcher: suspend (url: String, destFile: File, proxyPort: Int?) -> SafeFileFetchResult,
    ): GeoUpdateResult = withContext(Dispatchers.IO) {
        val finalUrl = applyGeoMirror(kind.defaultUrl, mirror).getOrElse { err ->
            return@withContext GeoUpdateResult.BlockedByPolicy(
                kind = kind,
                reason = err.message ?: "Blocked mirror URL",
            )
        }

        val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }
        runDir.mkdirs()
        val tmpFile = try {
            File.createTempFile("${kind.primaryFileName}-", ".tmp", runDir)
        } catch (e: Throwable) {
            if (e is CancellationException) throw e
            return@withContext GeoUpdateResult.Error(
                kind = kind,
                reason = e.message ?: "Failed to create temporary file for ${kind.primaryFileName}",
            )
        }

        try {
            val directResult = try {
                fetcher(finalUrl, tmpFile, null)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                SafeFileFetchResult.NetworkError(e.message)
            }

            val bytesWritten: Long
            val usedProxyFallback: Boolean
            when (directResult) {
                is SafeFileFetchResult.Ok -> {
                    bytesWritten = directResult.bytesWritten
                    usedProxyFallback = false
                }
                is SafeFileFetchResult.BlockedByPolicy -> {
                    // NEVER fall back to VPN proxy on SSRF / security policy rejection.
                    return@withContext GeoUpdateResult.BlockedByPolicy(kind, directResult.reason)
                }
                is SafeFileFetchResult.NetworkError -> {
                    if (validProxyPort == null) {
                        return@withContext GeoUpdateResult.Error(
                            kind = kind,
                            reason = directResult.reason ?: "Network error",
                        )
                    }
                    coroutineContext.ensureActive()
                    tmpFile.delete()
                    val proxiedResult = try {
                        fetcher(finalUrl, tmpFile, validProxyPort)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Throwable) {
                        SafeFileFetchResult.NetworkError(e.message)
                    }
                    when (proxiedResult) {
                        is SafeFileFetchResult.Ok -> {
                            bytesWritten = proxiedResult.bytesWritten
                            usedProxyFallback = true
                        }
                        is SafeFileFetchResult.BlockedByPolicy -> {
                            return@withContext GeoUpdateResult.BlockedByPolicy(kind, proxiedResult.reason)
                        }
                        is SafeFileFetchResult.NetworkError -> {
                            return@withContext GeoUpdateResult.Error(
                                kind = kind,
                                reason = proxiedResult.reason ?: directResult.reason ?: "Network error",
                            )
                        }
                    }
                }
            }

            val fileSize = if (tmpFile.isFile) tmpFile.length() else -1L
            if (bytesWritten < MIN_GEO_FILE_BYTES || fileSize < MIN_GEO_FILE_BYTES) {
                return@withContext GeoUpdateResult.Error(
                    kind = kind,
                    reason = "Downloaded file is unexpectedly small ($bytesWritten bytes)",
                )
            }
            if (bytesWritten > MAX_GEO_FILE_BYTES || fileSize > MAX_GEO_FILE_BYTES) {
                return@withContext GeoUpdateResult.BlockedByPolicy(
                    kind = kind,
                    reason = "Downloaded file exceeds ${MAX_GEO_FILE_BYTES / (1024 * 1024)} MiB limit",
                )
            }

            coroutineContext.ensureActive()
            val primary = File(runDir, kind.primaryFileName)
            FileIoUtils.replaceAtomically(tmpFile, primary, allowCopyFallback = true)
            for (mirrorName in kind.mirrorFileNames) {
                val mirrorFile = File(runDir, mirrorName)
                FileIoUtils.writeAtomic(mirrorFile, allowCopyFallback = true) { out ->
                    primary.inputStream().use { input ->
                        FileIoUtils.copyBounded(input, out, MAX_GEO_FILE_BYTES.toLong())
                    }
                }
            }
            GeoUpdateResult.Success(
                kind = kind,
                bytesWritten = fileSize,
                usedProxyFallback = usedProxyFallback,
            )
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            GeoUpdateResult.Error(
                kind = kind,
                reason = e.message ?: "Failed to save ${kind.primaryFileName}",
            )
        } finally {
            if (tmpFile.exists()) {
                runCatching { tmpFile.delete() }
            }
        }
    }
}
