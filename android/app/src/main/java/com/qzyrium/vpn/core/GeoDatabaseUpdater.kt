package com.qzyrium.vpn.core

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
    ): GeoUpdateResult = updateWithFetcher(
        kind = kind,
        runDir = runDir,
        mirror = mirror,
        proxyPort = proxyPort,
        fetcher = ::defaultFetch,
    )

    private fun defaultFetch(url: String, proxyPort: Int?): SafeFetchResult {
        val client = if (proxyPort != null) {
            NetworkClients.withLocalProxy(baseClient, proxyPort)
        } else {
            directClient
        }
        return SafeImageLoader.fetchHttpsResult(
            client = client,
            initialUrl = url,
            maxBytes = MAX_GEO_FILE_BYTES,
            checkDnsLocally = proxyPort == null,
            maxRedirects = MAX_REDIRECTS,
        )
    }

    internal suspend fun updateWithFetcher(
        kind: GeoDatabaseKind,
        runDir: File,
        mirror: String = "",
        proxyPort: Int? = null,
        fetcher: (url: String, proxyPort: Int?) -> SafeFetchResult,
    ): GeoUpdateResult = withContext(Dispatchers.IO) {
        val finalUrl = applyGeoMirror(kind.defaultUrl, mirror).getOrElse { err ->
            return@withContext GeoUpdateResult.BlockedByPolicy(
                kind = kind,
                reason = err.message ?: "Blocked mirror URL",
            )
        }

        val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }
        val directResult = try {
            fetcher(finalUrl, null)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            SafeFetchResult.NetworkError(e.message)
        }

        val bytes: ByteArray
        val usedProxyFallback: Boolean
        when (directResult) {
            is SafeFetchResult.Ok -> {
                bytes = directResult.bytes
                usedProxyFallback = false
            }
            is SafeFetchResult.BlockedByPolicy -> {
                // NEVER fall back to VPN proxy on SSRF / security policy rejection.
                return@withContext GeoUpdateResult.BlockedByPolicy(kind, directResult.reason)
            }
            is SafeFetchResult.NetworkError -> {
                if (validProxyPort == null) {
                    return@withContext GeoUpdateResult.Error(
                        kind = kind,
                        reason = directResult.reason ?: "Network error",
                    )
                }
                coroutineContext.ensureActive()
                val proxiedResult = try {
                    fetcher(finalUrl, validProxyPort)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Throwable) {
                    SafeFetchResult.NetworkError(e.message)
                }
                when (proxiedResult) {
                    is SafeFetchResult.Ok -> {
                        bytes = proxiedResult.bytes
                        usedProxyFallback = true
                    }
                    is SafeFetchResult.BlockedByPolicy -> {
                        return@withContext GeoUpdateResult.BlockedByPolicy(kind, proxiedResult.reason)
                    }
                    is SafeFetchResult.NetworkError -> {
                        return@withContext GeoUpdateResult.Error(
                            kind = kind,
                            reason = proxiedResult.reason ?: directResult.reason ?: "Network error",
                        )
                    }
                }
            }
        }

        if (bytes.size < MIN_GEO_FILE_BYTES) {
            return@withContext GeoUpdateResult.Error(
                kind = kind,
                reason = "Downloaded file is unexpectedly small (${bytes.size} bytes)",
            )
        }
        if (bytes.size > MAX_GEO_FILE_BYTES) {
            return@withContext GeoUpdateResult.BlockedByPolicy(
                kind = kind,
                reason = "Downloaded file exceeds ${MAX_GEO_FILE_BYTES / (1024 * 1024)} MiB limit",
            )
        }

        coroutineContext.ensureActive()
        try {
            runDir.mkdirs()
            val primary = File(runDir, kind.primaryFileName)
            FileIoUtils.writeAtomic(primary, allowCopyFallback = true) { out ->
                out.write(bytes)
            }
            for (mirrorName in kind.mirrorFileNames) {
                val mirrorFile = File(runDir, mirrorName)
                FileIoUtils.writeAtomic(mirrorFile, allowCopyFallback = true) { out ->
                    out.write(bytes)
                }
            }
            GeoUpdateResult.Success(
                kind = kind,
                bytesWritten = bytes.size.toLong(),
                usedProxyFallback = usedProxyFallback,
            )
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            GeoUpdateResult.Error(
                kind = kind,
                reason = e.message ?: "Failed to save ${kind.primaryFileName}",
            )
        }
    }
}
