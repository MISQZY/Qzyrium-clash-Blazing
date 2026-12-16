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
import java.util.concurrent.TimeUnit

/**
 * Checks exit IP & streaming/AI service availability through Mihomo's local proxy
 * (`127.0.0.1:<mixedPort>`), matching Qzyrium Desktop GeoCheck presets.
 */
object ServiceCheckRunner {
    private val json = Json { ignoreUnknownKeys = true }
    private const val MAX_SNIPPET_BYTES = 16_384L
    private const val UA =
        "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"

    private data class Target(
        val id: String,
        val name: String,
        val url: String,
        val blockedMarkers: List<String> = emptyList(),
    )

    private val PRESET_TARGETS = listOf(
        Target("netflix", "Netflix", "https://www.netflix.com/title/80018499", listOf("not available")),
        Target("youtube", "YouTube", "https://www.youtube.com/premium", listOf("is not available in your country")),
        Target("chatgpt", "ChatGPT", "https://chatgpt.com/cdn-cgi/trace", listOf("loc=RU", "loc=CN", "loc=BY", "loc=IR")),
        Target("claude", "Claude AI", "https://claude.ai/login", listOf("app-unavailable-in-region")),
        Target("gemini", "Google Gemini", "https://gemini.google.com/", listOf("not currently supported")),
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
                ipDeferred.await() to checksDeferred.awaitAll()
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
            val code = (obj["country_code"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val isp = ((obj["connection"] as? JsonObject)?.get("isp") as? JsonPrimitive)?.contentOrNull.orEmpty()
            ExitIpInfo(ip = ip, country = country, countryCode = code, isp = isp)
        }
    }.getOrNull()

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
                val snippet = runCatching { resp.peekBody(MAX_SNIPPET_BYTES).string() }.getOrDefault("")
                val blockedByText = target.blockedMarkers.any { m ->
                    snippet.contains(m, ignoreCase = true)
                }
                val ok = code in 200..399 && !blockedByText
                val status = when {
                    blockedByText -> "Region Blocked"
                    ok -> "Available ($code)"
                    else -> "HTTP $code"
                }
                ServiceCheckResultItem(
                    id = target.id,
                    name = target.name,
                    available = ok,
                    statusText = status,
                    latencyMs = elapsed,
                )
            }
        }.getOrElse { err ->
            ServiceCheckResultItem(
                id = target.id,
                name = target.name,
                available = false,
                statusText = err.javaClass.simpleName,
                latencyMs = System.currentTimeMillis() - start,
            )
        }
    }
}
