package com.qzyrium.vpn.core

import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ServiceCheckContentMatcherDto
import com.qzyrium.vpn.ServiceCheckTargetDto
import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.IOException
import java.io.InterruptedIOException
import java.net.ConnectException
import java.net.ProtocolException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.util.Locale
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException

enum class ServiceCheckPreset(val wireValue: String) {
    NETFLIX("netflix"),
    YOUTUBE_PREMIUM("youtube-premium"),
    CHATGPT("chatgpt"),
    GEMINI("gemini"),
    NOTEBOOKLM("notebooklm"),
    CLAUDE("claude"),
    GOOGLE_SEARCH("google-search"),
    TIKTOK("tiktok"),
    SPOTIFY("spotify"),
    DISNEY("disney"),
    GENERIC("generic");

    companion object {
        fun fromWire(value: String?): ServiceCheckPreset =
            entries.firstOrNull { it.wireValue.equals(value, ignoreCase = true) } ?: GENERIC
    }
}

data class ServiceCheckTarget(
    val id: String,
    val name: String,
    val url: String,
    val expected: String = "200-399",
    val kind: String = "http",
    val preset: ServiceCheckPreset? = null,
    val content: ServiceCheckContentMatcherDto? = null,
) {
    fun toDto(): ServiceCheckTargetDto = ServiceCheckTargetDto(
        id = id,
        name = name,
        url = url,
        expected = expected,
        kind = kind,
        preset = preset?.wireValue,
        content = content,
    )
}

/**
 * Checks exit IP & streaming/AI service availability through Mihomo's local proxy
 * (`127.0.0.1:<mixedPort>`), delegating response classification to Rust
 * `qzyrium_core::service_check::classify_service_check_response` via `NativeCore`.
 */
object ServiceCheckRunner {
    private const val MAX_SNIPPET_BYTES = 512 * 1024L
    private const val MAX_REDIRECTS = 5
    private const val NETFLIX_ORIGINALS_PROBE_URL = "https://www.netflix.com/title/80197526"
    private val REDIRECT_CODES = setOf(301, 302, 303, 307, 308)

    private val checkBaseClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(7, TimeUnit.SECONDS)
            .readTimeout(7, TimeUnit.SECONDS)
            .callTimeout(10, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }

    private val checkNoRedirectClient get() = checkBaseClient

    private suspend fun executeWithSafeRedirects(
        client: OkHttpClient,
        initialUrl: String,
        followRedirects: Boolean,
        maxRedirects: Int = MAX_REDIRECTS,
    ): Response {
        var currentUrl = initialUrl
        val hops = if (followRedirects) maxRedirects else 0
        for (hop in 0..hops) {
            currentCoroutineContext().ensureActive()
            if (!SafeImageLoader.isValidHttpsExternalUrl(currentUrl)) {
                throw SsrfBlockedException("Blocked URL: $currentUrl")
            }
            val req = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", UA)
                .build()
            val resp = client.newCall(req).awaitResponse()
            if (!followRedirects || resp.code !in REDIRECT_CODES) {
                return resp
            }
            val location = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
            if (location == null) {
                return resp
            }
            val resolved = resp.request.url.resolve(location)
            resp.close()
            if (resolved == null) {
                throw SsrfBlockedException("Invalid redirect URL")
            }
            if (!resolved.scheme.equals("https", ignoreCase = true) ||
                !SafeImageLoader.isValidHttpsExternalUrl(resolved.toString())
            ) {
                throw SsrfBlockedException("Blocked redirect target: ${resolved.host}")
            }
            if (hop == hops) {
                throw ProtocolException("Too many redirects")
            }
            currentUrl = resolved.toString()
        }
        throw ProtocolException("Too many redirects")
    }

    private const val UA =
        "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"

    private val TRACE_LOC_REGEX = Regex("""(?m)^loc=([A-Za-z]{2})\s*$""")
    private val COUNTRY_CODE_JSON_REGEX = Regex(""""(?:countryCode|country_code|country)"\s*:\s*"([A-Za-z]{2})"""")
    private val NETFLIX_URL_REGION_REGEX = Regex("""netflix\.com/([a-z]{2})(?:-[a-z]{2})?/""", RegexOption.IGNORE_CASE)

    /** Fallback target list used only when `libqzyrium_mobile.so` is unavailable. */
    private val FALLBACK_GEOCHECK_TARGETS: List<ServiceCheckTarget> = listOf(
        regionalTarget("netflix", "Netflix", "https://www.netflix.com/title/70143836", "200"),
        regionalTarget("youtube-premium", "YouTube Premium", "https://www.youtube.com/premium", "200"),
        regionalTarget("chatgpt", "ChatGPT", "https://api.openai.com/compliance/cookie_requirements", "200"),
        regionalTarget("gemini", "Google Gemini", "https://gemini.google.com/", "200-399"),
        regionalTarget("claude", "Claude", "https://claude.ai/login", "200-399"),
        regionalTarget("google-search", "Google Search", "https://www.google.com/search?q=google", "200"),
        regionalTarget("tiktok", "TikTok", "https://www.tiktok.com/", "200-399"),
        regionalTarget("spotify", "Spotify", "https://open.spotify.com/", "200-399"),
        regionalTarget("disney", "Disney+", "https://www.disneyplus.com/", "200-399"),
        httpTarget("telegram", "Telegram", "https://web.telegram.org/", "200-399"),
    )

    private fun regionalTarget(id: String, name: String, url: String, expected: String) =
        ServiceCheckTarget(
            id = id,
            name = name,
            url = url,
            expected = expected,
            kind = "regional",
            preset = ServiceCheckPreset.fromWire(id),
        )

    private fun httpTarget(id: String, name: String, url: String, expected: String) =
        ServiceCheckTarget(
            id = id,
            name = name,
            url = url,
            expected = expected,
            kind = "http",
            preset = null,
        )

    private fun ServiceCheckTargetDto.toTarget(): ServiceCheckTarget {
        val resolvedKind = kind?.lowercase(Locale.US) ?: "http"
        val resolvedPreset = if (resolvedKind == "regional") {
            ServiceCheckPreset.fromWire(preset ?: id)
        } else {
            null
        }
        return ServiceCheckTarget(
            id = id,
            name = name,
            url = url,
            expected = expected.ifBlank { "200-399" },
            kind = resolvedKind,
            preset = resolvedPreset,
            content = content,
        )
    }

    /** Fallback connectivity endpoints used only when `libqzyrium_mobile.so` is unavailable. */
    private val FALLBACK_DEFAULT_TARGETS: List<ServiceCheckTarget> = listOf(
        httpTarget("cloudflare", "Cloudflare", "https://cp.cloudflare.com/generate_204", "204"),
        httpTarget("google", "Google", AppConstants.DEFAULT_DELAY_TEST_URL, "204"),
        httpTarget("github", "GitHub", "https://github.com/robots.txt", "200-399"),
        httpTarget("youtube", "YouTube", "https://www.youtube.com/generate_204", "204"),
        httpTarget("telegram-default", "Telegram", "https://web.telegram.org/", "200-399"),
        httpTarget("discord", "Discord", "https://discord.com/api/v10/gateway", "200-399"),
        httpTarget("openai", "OpenAI", "https://api.openai.com/v1/models", "200-499"),
    )

    private val DATACENTER_KEYWORDS = listOf(
        "amazon", "aws", "google cloud", "microsoft", "azure", "digitalocean",
        "hetzner", "ovh", "vultr", "linode", "akamai", "cloudflare", "oracle",
        "choopa", "m247", "datacamp", "hosting", "server", "cloud", "vps",
    )

    private fun loadTargets(presetGroup: String): List<ServiceCheckTarget> {
        val presets = NativeCore.safeServiceCheckPresets()
        val nativeTargets = if (presetGroup.equals("default", ignoreCase = true)) {
            presets?.default
        } else {
            presets?.geocheck
        }
        if (!nativeTargets.isNullOrEmpty()) {
            return nativeTargets.map { it.toTarget() }
        }
        return if (presetGroup.equals("default", ignoreCase = true)) {
            FALLBACK_DEFAULT_TARGETS
        } else {
            FALLBACK_GEOCHECK_TARGETS
        }
    }

    suspend fun runChecks(
        mixedPort: Int,
        presetGroup: String = "geocheck",
    ): Pair<ExitIpInfo?, List<ServiceCheckResultItem>> =
        withContext(Dispatchers.IO) {
            val targets = loadTargets(presetGroup)
            if (NativeCore.isLoaded) {
                val nativeRun = NativeCore.safeRunServiceChecks(
                    mixedPort = mixedPort,
                    nodeName = "",
                    targets = targets.map { it.toDto() },
                )
                if (nativeRun != null && nativeRun.ok) {
                    val ipInfo = nativeRun.ipInfo
                        ?.takeIf { it.ip.isNotBlank() }
                        ?.let { info ->
                            ExitIpInfo(
                                ip = info.ip,
                                country = info.country.orEmpty(),
                                countryCode = info.countryCode?.trim()?.uppercase(Locale.US).orEmpty(),
                                city = info.city.orEmpty(),
                                isp = info.isp.orEmpty(),
                                asn = info.asn.orEmpty(),
                                ipType = info.ipType.orEmpty(),
                            )
                        }
                    val fallbackRegion = ipInfo?.countryCode.orEmpty()
                    val mappedResults = nativeRun.results.map { item ->
                        val statusKind = item.status.ifBlank { "unreachable" }
                        val resolvedRegion = item.region?.trim()?.uppercase(Locale.US).orEmpty().ifBlank {
                            if (fallbackRegion.length == 2 && statusKind != "unreachable") fallbackRegion else ""
                        }
                        val statusText = item.details?.takeIf { it.isNotBlank() }
                            ?: item.httpStatus?.let { "HTTP $it" }
                            ?: statusKind
                        ServiceCheckResultItem(
                            id = item.id,
                            name = item.name,
                            available = statusKind == "available",
                            statusKind = statusKind,
                            statusText = statusText,
                            region = resolvedRegion,
                            latencyMs = (item.delay ?: 0L).coerceAtLeast(0L),
                        )
                    }
                    return@withContext ipInfo to mappedResults
                }
            }

            val proxyClient = NetworkClients.withLocalProxy(checkBaseClient, mixedPort)

            coroutineScope {
                val ipDeferred = async { fetchExitIp(proxyClient) }
                val checksDeferred = targets.map { target ->
                    async { checkTarget(proxyClient, target) }
                }
                val ipInfo = ipDeferred.await()
                val fallbackRegion = ipInfo?.countryCode?.trim()?.uppercase(Locale.US).orEmpty()
                val results = checksDeferred.awaitAll().map { item ->
                    if (item.region.isBlank() && fallbackRegion.length == 2 && item.statusKind != "unreachable") {
                        item.copy(region = fallbackRegion)
                    } else {
                        item
                    }
                }
                ipInfo to results
            }
        }

    private suspend fun fetchExitIp(client: OkHttpClient): ExitIpInfo? = try {
        executeWithSafeRedirects(
            client = client,
            initialUrl = AppConstants.DEFAULT_GEOIP_LOOKUP_URL,
            followRedirects = true,
        ).use { resp ->
            if (!resp.isSuccessful) return@use null
            val body = resp.peekBody(MAX_SNIPPET_BYTES).string()
            val obj = JsonFormats.Default.decodeFromString<JsonObject>(body)
            if ((obj["success"] as? JsonPrimitive)?.booleanOrNull == false) return@use null
            val ip = (obj["ip"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
                ?: return@use null
            val country = (obj["country"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val code = (obj["country_code"] as? JsonPrimitive)?.contentOrNull
                ?.trim()
                ?.uppercase(Locale.US)
                .orEmpty()
            val city = (obj["city"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val connObj = obj["connection"] as? JsonObject
            val isp = (connObj?.get("isp") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val org = (connObj?.get("org") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val asnNum = (connObj?.get("asn") as? JsonPrimitive)?.longOrNull
            val asn = asnNum?.takeIf { it > 0L }?.let { "AS$it" }.orEmpty()
            val combined = "${org.lowercase(Locale.US)} ${isp.lowercase(Locale.US)}".trim()
            val ipType = when {
                combined.isEmpty() -> ""
                DATACENTER_KEYWORDS.any { combined.contains(it) } -> "datacenter"
                else -> "residential"
            }
            ExitIpInfo(
                ip = ip,
                country = country,
                countryCode = code,
                city = city,
                isp = isp,
                asn = asn,
                ipType = ipType,
            )
        }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        null
    }

    internal fun detectRegionFromResponse(target: ServiceCheckTarget, snippet: String, finalUrl: String): String {
        if (target.preset == ServiceCheckPreset.CHATGPT) {
            TRACE_LOC_REGEX.find(snippet)?.groupValues?.getOrNull(1)?.let {
                return it.uppercase(Locale.US)
            }
        }
        COUNTRY_CODE_JSON_REGEX.find(snippet)?.groupValues?.getOrNull(1)?.let {
            return it.uppercase(Locale.US)
        }
        if (target.preset == ServiceCheckPreset.NETFLIX) {
            NETFLIX_URL_REGION_REGEX.find(finalUrl)?.groupValues?.getOrNull(1)?.takeIf { it.isNotBlank() }?.let {
                return it.uppercase(Locale.US)
            }
        }
        return ""
    }

    internal fun matchesExpectedStatus(expected: String, code: Int): Boolean =
        expected.split('/', ',').any { raw ->
            val part = raw.trim()
            val dash = part.indexOf('-')
            if (dash > 0) {
                val min = part.substring(0, dash).trim().toIntOrNull()
                val max = part.substring(dash + 1).trim().toIntOrNull()
                min != null && max != null && code in min..max
            } else {
                part.toIntOrNull() == code
            }
        }

    private suspend fun probeNetflixOriginals(followClient: OkHttpClient): Boolean = try {
        executeWithSafeRedirects(
            client = followClient,
            initialUrl = NETFLIX_ORIGINALS_PROBE_URL,
            followRedirects = true,
        ).use { it.code == 200 }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Throwable) {
        false
    }

    private suspend fun classifyResponse(
        followClient: OkHttpClient,
        target: ServiceCheckTarget,
        code: Int,
        snippet: String,
        finalUrl: String,
        detectedRegion: String,
    ): Pair<Triple<String, Boolean, String>, String> {
        val nativeResult = NativeCore.safeClassifyServiceCheck(
            target = target.toDto(),
            statusCode = code,
            body = snippet,
            finalUrl = finalUrl,
            regionHint = detectedRegion,
        )
        if (nativeResult != null) {
            val region = nativeResult.region?.takeIf { it.isNotBlank() } ?: detectedRegion
            if (nativeResult.needsNetflixOriginalsProbe) {
                val outcome = if (probeNetflixOriginals(followClient)) {
                    Triple("restricted", false, "Originals only")
                } else {
                    Triple("blocked", false, "HTTP 404")
                }
                return outcome to region
            }
            val status = nativeResult.status
            val details = nativeResult.details?.takeIf { it.isNotBlank() } ?: "HTTP $code"
            return Triple(status, status == "available", details) to region
        }

        // Minimal HTTP fallback when libqzyrium_mobile.so is unavailable or predates classifyServiceCheck.
        if (target.kind == "regional" && target.preset == ServiceCheckPreset.NETFLIX && code == 404) {
            val outcome = if (probeNetflixOriginals(followClient)) {
                Triple("restricted", false, "Originals only")
            } else {
                Triple("blocked", false, "HTTP 404")
            }
            return outcome to detectedRegion
        }
        val fallback = when {
            matchesExpectedStatus(target.expected, code) -> Triple("available", true, "HTTP $code")
            code == 429 -> Triple("challenged", false, "CAPTCHA")
            code == 403 || code == 451 -> Triple("blocked", false, "HTTP $code")
            else -> Triple("rejected", false, "HTTP $code")
        }
        return fallback to detectedRegion
    }

    private suspend fun checkTarget(
        proxyClient: OkHttpClient,
        target: ServiceCheckTarget,
    ): ServiceCheckResultItem {
        val start = System.currentTimeMillis()
        return try {
            executeWithSafeRedirects(
                client = proxyClient,
                initialUrl = target.url,
                followRedirects = target.kind != "http",
            ).use { resp ->
                val elapsed = System.currentTimeMillis() - start
                val code = resp.code
                val finalUrl = resp.request.url.toString()
                val snippet = try {
                    resp.peekBody(MAX_SNIPPET_BYTES).string()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Throwable) {
                    ""
                }
                val detectedRegion = detectRegionFromResponse(target, snippet, finalUrl)
                val (classified, region) = classifyResponse(
                    followClient = proxyClient,
                    target = target,
                    code = code,
                    snippet = snippet,
                    finalUrl = finalUrl,
                    detectedRegion = detectedRegion,
                )
                val (kind, ok, statusText) = classified
                ServiceCheckResultItem(
                    id = target.id,
                    name = target.name,
                    available = ok,
                    statusKind = kind,
                    statusText = statusText,
                    region = region,
                    latencyMs = elapsed,
                )
            }
        } catch (e: CancellationException) {
            throw e
        } catch (err: Throwable) {
            ServiceCheckResultItem(
                id = target.id,
                name = target.name,
                available = false,
                statusKind = "unreachable",
                statusText = classifyNetworkError(err),
                region = "",
                latencyMs = System.currentTimeMillis() - start,
            )
        }
    }

    internal fun classifyNetworkError(err: Throwable): String = when (err) {
        is SocketTimeoutException -> "Timeout"
        is UnknownHostException -> "DNS Error"
        is SSLException -> "TLS Error"
        is ConnectException -> "Connection Refused"
        is SocketException -> "Connection Reset"
        is ProtocolException -> "Protocol Error"
        is InterruptedIOException -> "Interrupted"
        is IOException -> "Network Error"
        else -> "Error"
    }
}
