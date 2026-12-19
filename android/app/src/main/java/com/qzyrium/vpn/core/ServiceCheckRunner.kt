package com.qzyrium.vpn.core

import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ServiceCheckContentMatcherDto
import com.qzyrium.vpn.ServiceCheckTargetDto
import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import java.util.Locale
import java.util.concurrent.TimeUnit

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
)

/**
 * Checks exit IP & streaming/AI service availability through Mihomo's local proxy
 * (`127.0.0.1:<mixedPort>`), synchronized with `crates/qzyrium-core/src/service_check.rs`.
 */
object ServiceCheckRunner {
    private const val MAX_SNIPPET_BYTES = 512 * 1024L
    private const val NETFLIX_ORIGINALS_PROBE_URL = "https://www.netflix.com/title/80197526"

    private val checkBaseClient by lazy {
        NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(7, TimeUnit.SECONDS)
            .readTimeout(7, TimeUnit.SECONDS)
            .callTimeout(10, TimeUnit.SECONDS)
            .followRedirects(true)
            .build()
    }

    private val checkNoRedirectClient by lazy {
        checkBaseClient.newBuilder()
            .followRedirects(false)
            .build()
    }

    private const val UA =
        "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"

    private val TRACE_LOC_REGEX = Regex("""(?m)^loc=([A-Za-z]{2})\s*$""")
    private val COUNTRY_CODE_JSON_REGEX = Regex(""""(?:countryCode|country_code|country)"\s*:\s*"([A-Za-z]{2})"""")
    private val NETFLIX_URL_REGION_REGEX = Regex("""netflix\.com/([a-z]{2})(?:-[a-z]{2})?/""", RegexOption.IGNORE_CASE)
    private val CHALLENGE_MARKERS = listOf(
        "captcha",
        "cf-challenge",
        "cf-chl-",
        "challenge-platform",
        "verify you are human",
        "just a moment",
        "g-recaptcha",
        "unusual traffic",
    )

    /** Synchronized 10-target fallback matching `qzyrium_core::service_check::remnawave_geocheck_targets()`. */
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

    private fun loadGeocheckTargets(): List<ServiceCheckTarget> {
        val nativeTargets = NativeCore.safeServiceCheckPresets()?.geocheck
        if (!nativeTargets.isNullOrEmpty()) {
            return nativeTargets.map { it.toTarget() }
        }
        return FALLBACK_GEOCHECK_TARGETS
    }

    suspend fun runChecks(mixedPort: Int): Pair<ExitIpInfo?, List<ServiceCheckResultItem>> =
        withContext(Dispatchers.IO) {
            val followClient = NetworkClients.withLocalProxy(checkBaseClient, mixedPort)
            val noRedirectClient = NetworkClients.withLocalProxy(checkNoRedirectClient, mixedPort)
            val targets = loadGeocheckTargets()

            coroutineScope {
                val ipDeferred = async { fetchExitIp(followClient) }
                val checksDeferred = targets.map { target ->
                    val client = if (target.kind == "http") noRedirectClient else followClient
                    async { checkTarget(client, followClient, target) }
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

    private fun fetchExitIp(client: OkHttpClient): ExitIpInfo? = runCatching {
        val req = Request.Builder()
            .url("https://ipwho.is/")
            .header("User-Agent", UA)
            .build()
        client.newCall(req).execute().use { resp ->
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
            val isp = ((obj["connection"] as? JsonObject)?.get("isp") as? JsonPrimitive)?.contentOrNull.orEmpty()
            ExitIpInfo(ip = ip, country = country, countryCode = code, city = city, isp = isp)
        }
    }.getOrNull()

    private fun detectRegionFromResponse(target: ServiceCheckTarget, snippet: String, finalUrl: String): String {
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

    private fun matchesExpectedStatus(expected: String, code: Int): Boolean =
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

    private fun extractJsonPath(body: String, path: String): String? = runCatching {
        var cur: JsonElement = JsonFormats.Default.parseToJsonElement(body)
        for (seg in path.split('.')) {
            if (seg.isEmpty()) continue
            cur = (cur as? JsonObject)?.get(seg) ?: return@runCatching null
        }
        (cur as? JsonPrimitive)?.takeIf { it.isString }?.content ?: cur.toString()
    }.getOrNull()

    private fun classifyResponse(
        followClient: OkHttpClient,
        target: ServiceCheckTarget,
        code: Int,
        snippet: String,
        lower: String,
        finalUrl: String,
    ): Triple<String, Boolean, String> {
        val challenged = code == 429 || CHALLENGE_MARKERS.any { lower.contains(it) }
        when (target.kind) {
            "content" -> {
                val matcher = target.content
                if (matcher != null) {
                    val isJson = matcher.source == "json"
                    val hay = if (isJson) {
                        extractJsonPath(snippet, matcher.path.orEmpty()).orEmpty()
                    } else {
                        snippet
                    }
                    val hayLower = hay.lowercase(Locale.US)
                    val availLower = matcher.available.lowercase(Locale.US)
                    fun matchesVal(needle: String): Boolean =
                        if (isJson) hayLower == needle else hayLower.contains(needle)

                    return when {
                        !matchesExpectedStatus(target.expected, code) -> {
                            val status = if (code == 403 || code == 451) "blocked" else "rejected"
                            Triple(status, false, "HTTP $code")
                        }
                        !matcher.blocked.isNullOrEmpty() &&
                            matchesVal(matcher.blocked.lowercase(Locale.US)) ->
                            Triple("blocked", false, "HTTP $code")
                        matchesVal(availLower) ->
                            Triple("available", true, "HTTP $code")
                        else ->
                            Triple("unknown", false, "HTTP $code")
                    }
                }
                return if (matchesExpectedStatus(target.expected, code)) {
                    Triple("available", true, "HTTP $code")
                } else {
                    Triple("rejected", false, "HTTP $code")
                }
            }
            "regional" -> {
                val preset = target.preset ?: ServiceCheckPreset.GENERIC
                if (preset == ServiceCheckPreset.NETFLIX && code == 404) {
                    val originalsOk = runCatching {
                        val origReq = Request.Builder()
                            .url(NETFLIX_ORIGINALS_PROBE_URL)
                            .header("User-Agent", UA)
                            .build()
                        followClient.newCall(origReq).execute().use { it.code == 200 }
                    }.getOrDefault(false)
                    return if (originalsOk) {
                        Triple("restricted", false, "Originals only")
                    } else {
                        Triple("blocked", false, "HTTP 404")
                    }
                }
                if (challenged) {
                    return Triple("challenged", false, "CAPTCHA")
                }
                return when (preset) {
                    ServiceCheckPreset.NETFLIX -> {
                        if (code == 200 && lower.contains("netflix")) {
                            Triple("available", true, "Full")
                        } else if (code == 404) {
                            Triple("restricted", false, "Originals only")
                        } else {
                            Triple("blocked", false, "HTTP $code")
                        }
                    }
                    ServiceCheckPreset.YOUTUBE_PREMIUM -> {
                        if (code == 200 &&
                            !lower.contains("not available in your country") &&
                            (lower.contains("ad-free") || lower.contains("youtube premium"))
                        ) {
                            Triple("available", true, "Full")
                        } else {
                            Triple("blocked", false, "Not available")
                        }
                    }
                    ServiceCheckPreset.CHATGPT -> {
                        if (code == 200) {
                            val hasConsentFlag = runCatching {
                                val obj = JsonFormats.Default.decodeFromString<JsonObject>(snippet)
                                (obj["cookie_consent_required"] as? JsonPrimitive)?.booleanOrNull != null
                            }.getOrDefault(false)
                            if (hasConsentFlag ||
                                (!lower.contains("unsupported_country") && !lower.contains("access denied"))
                            ) {
                                Triple("available", true, "Clean")
                            } else {
                                Triple("blocked", false, "Unsupported country")
                            }
                        } else {
                            Triple("blocked", false, "HTTP $code")
                        }
                    }
                    ServiceCheckPreset.GEMINI, ServiceCheckPreset.NOTEBOOKLM -> {
                        if (code == 403 ||
                            code == 451 ||
                            lower.contains("isn't supported in your country") ||
                            lower.contains("not available in your country") ||
                            finalUrl.contains("unsupported")
                        ) {
                            Triple("blocked", false, "Unsupported region")
                        } else if (matchesExpectedStatus(target.expected, code)) {
                            Triple("available", true, "Clean")
                        } else {
                            Triple("rejected", false, "HTTP $code")
                        }
                    }
                    ServiceCheckPreset.CLAUDE -> {
                        if (code == 403 ||
                            code == 451 ||
                            lower.contains("app unavailable") ||
                            lower.contains("not available in your region")
                        ) {
                            Triple("blocked", false, "Unsupported region")
                        } else if (matchesExpectedStatus(target.expected, code)) {
                            Triple("available", true, "Clean")
                        } else {
                            Triple("rejected", false, "HTTP $code")
                        }
                    }
                    ServiceCheckPreset.GOOGLE_SEARCH -> {
                        if (code == 200 && !lower.contains("unusual traffic")) {
                            Triple("available", true, "Clean")
                        } else {
                            Triple("challenged", false, "CAPTCHA")
                        }
                    }
                    ServiceCheckPreset.DISNEY, ServiceCheckPreset.TIKTOK -> {
                        if (code == 403 ||
                            code == 451 ||
                            lower.contains("not available in your region") ||
                            lower.contains("unavailable in your country")
                        ) {
                            Triple("blocked", false, "Geo-blocked")
                        } else if (matchesExpectedStatus(target.expected, code)) {
                            Triple("available", true, "Full")
                        } else {
                            Triple("rejected", false, "HTTP $code")
                        }
                    }
                    ServiceCheckPreset.SPOTIFY, ServiceCheckPreset.GENERIC -> {
                        if (code == 403 || code == 451 || lower.contains("not available in your country")) {
                            Triple("blocked", false, "HTTP $code")
                        } else if (matchesExpectedStatus(target.expected, code)) {
                            Triple("available", true, "HTTP $code")
                        } else {
                            Triple("rejected", false, "HTTP $code")
                        }
                    }
                }
            }
            else -> {
                return when {
                    matchesExpectedStatus(target.expected, code) -> Triple("available", true, "HTTP $code")
                    challenged -> Triple("challenged", false, "CAPTCHA")
                    code == 403 || code == 451 -> Triple("blocked", false, "HTTP $code")
                    else -> Triple("rejected", false, "HTTP $code")
                }
            }
        }
    }

    private fun checkTarget(
        client: OkHttpClient,
        followClient: OkHttpClient,
        target: ServiceCheckTarget,
    ): ServiceCheckResultItem {
        val start = System.currentTimeMillis()
        return runCatching {
            val req = Request.Builder()
                .url(target.url)
                .header("User-Agent", UA)
                .build()
            client.newCall(req).execute().use { resp ->
                val elapsed = System.currentTimeMillis() - start
                val code = resp.code
                val finalUrl = resp.request.url.toString()
                val snippet = runCatching { resp.peekBody(MAX_SNIPPET_BYTES).string() }.getOrDefault("")
                val lower = snippet.lowercase(Locale.US)
                val detectedRegion = detectRegionFromResponse(target, snippet, finalUrl)
                val (kind, ok, statusText) = classifyResponse(
                    followClient = followClient,
                    target = target,
                    code = code,
                    snippet = snippet,
                    lower = lower,
                    finalUrl = finalUrl,
                )
                ServiceCheckResultItem(
                    id = target.id,
                    name = target.name,
                    available = ok,
                    statusKind = kind,
                    statusText = statusText,
                    region = detectedRegion,
                    latencyMs = elapsed,
                )
            }
        }.getOrElse { err ->
            ServiceCheckResultItem(
                id = target.id,
                name = target.name,
                available = false,
                statusKind = "unreachable",
                statusText = err.javaClass.simpleName,
                region = "",
                latencyMs = System.currentTimeMillis() - start,
            )
        }
    }
}
