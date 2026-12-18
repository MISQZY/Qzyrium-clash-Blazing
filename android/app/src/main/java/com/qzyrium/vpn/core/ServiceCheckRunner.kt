package com.qzyrium.vpn.core

import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import java.net.InetSocketAddress
import java.net.Proxy
import java.util.Locale
import java.util.concurrent.TimeUnit

/**
 * Checks exit IP & streaming/AI service availability through Mihomo's local proxy
 * (`127.0.0.1:<mixedPort>`), matching Qzyrium Desktop GeoCheck presets and region parsing.
 */
object ServiceCheckRunner {
    private val json = Json { ignoreUnknownKeys = true }
    private const val MAX_SNIPPET_BYTES = 65_536L
    private const val UA =
        "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"

    private val TRACE_LOC_REGEX = Regex("""(?m)^loc=([A-Za-z]{2})\s*$""")
    private val COUNTRY_CODE_JSON_REGEX = Regex(""""(?:countryCode|country_code|country)"\s*:\s*"([A-Za-z]{2})"""")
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

    private data class Target(
        val id: String,
        val name: String,
        val url: String,
        val blockedMarkers: List<String> = emptyList(),
    )

    private val PRESET_TARGETS = listOf(
        Target("netflix", "Netflix", "https://www.netflix.com/title/80018499", listOf("not available")),
        Target("youtube", "YouTube", "https://www.youtube.com/premium", listOf("is not available in your country", "not available in your country")),
        Target("chatgpt", "ChatGPT", "https://chatgpt.com/cdn-cgi/trace", listOf("loc=RU", "loc=CN", "loc=BY", "loc=IR")),
        Target("claude", "Claude AI", "https://claude.ai/login", listOf("app-unavailable-in-region", "app unavailable")),
        Target("gemini", "Google Gemini", "https://gemini.google.com/", listOf("not currently supported", "isn't supported in your country")),
        Target("tiktok", "TikTok", "https://www.tiktok.com/api/v1/web-cookie-privacy/config", emptyList()),
        Target("disney", "Disney+", "https://www.disneyplus.com/", listOf("not available in your region")),
    )

    suspend fun runChecks(mixedPort: Int): Pair<ExitIpInfo?, List<ServiceCheckResultItem>> =
        withContext(Dispatchers.IO) {
            val proxy = Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", mixedPort))
            val client = NetworkClients.sharedHttpClient.newBuilder()
                .proxy(proxy)
                .connectTimeout(7, TimeUnit.SECONDS)
                .readTimeout(7, TimeUnit.SECONDS)
                .callTimeout(10, TimeUnit.SECONDS)
                .followRedirects(true)
                .build()

            coroutineScope {
                val ipDeferred = async { fetchExitIp(client) }
                val checksDeferred = PRESET_TARGETS.map { target ->
                    async { checkTarget(client, target) }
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
            val obj = json.decodeFromString<JsonObject>(body)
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

    private fun detectRegionFromResponse(targetId: String, snippet: String, finalUrl: String): String {
        if (targetId == "chatgpt") {
            TRACE_LOC_REGEX.find(snippet)?.groupValues?.getOrNull(1)?.let {
                return it.uppercase(Locale.US)
            }
        }
        COUNTRY_CODE_JSON_REGEX.find(snippet)?.groupValues?.getOrNull(1)?.let {
            return it.uppercase(Locale.US)
        }
        if (targetId == "netflix") {
            val urlRegion = Regex("""netflix\.com/([a-z]{2})(?:-[a-z]{2})?/""", RegexOption.IGNORE_CASE)
                .find(finalUrl)
                ?.groupValues
                ?.getOrNull(1)
            if (!urlRegion.isNullOrBlank()) {
                return urlRegion.uppercase(Locale.US)
            }
        }
        return ""
    }

    private fun checkTarget(client: OkHttpClient, target: Target): ServiceCheckResultItem {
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
                val detectedRegion = detectRegionFromResponse(target.id, snippet, finalUrl)
                val blockedByText = target.blockedMarkers.any { m ->
                    lower.contains(m.lowercase(Locale.US))
                }
                val challenged = code == 429 || CHALLENGE_MARKERS.any { lower.contains(it) }
                val (kind, ok, statusText) = when {
                    challenged -> Triple("challenged", false, "CAPTCHA")
                    blockedByText || code == 403 || code == 451 -> Triple("blocked", false, "HTTP $code")
                    code in 200..399 -> Triple("available", true, "HTTP $code")
                    else -> Triple("blocked", false, "HTTP $code")
                }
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
