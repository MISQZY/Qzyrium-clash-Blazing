package com.qzyrium.vpn.core

import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.TrafficSample
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.ConnectionPool
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

/**
 * Mihomo Clash External Controller REST + WebSocket client.
 */
class MihomoApiClient(
    @Volatile var port: Int = 9095,
    @Volatile var secret: String = NetworkClients.sessionControllerSecret,
) {
    private val json = Json { ignoreUnknownKeys = true }
    private val mediaTypeJson = "application/json; charset=utf-8".toMediaType()

    // Loopback-only client: omit pingInterval and use short 30s idle keep-alive
    // so OkHttp does not keep background cleanup threads/sockets alive for 5 minutes.
    private val loopbackPool = ConnectionPool(2, 30, TimeUnit.SECONDS)
    private val client = NetworkClients.sharedHttpClient.newBuilder()
        .connectionPool(loopbackPool)
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .build()

    private val groupDelayClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectionPool(loopbackPool)
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(35, TimeUnit.SECONDS)
        .callTimeout(40, TimeUnit.SECONDS)
        .build()

    fun evictIdleConnections() {
        runCatching { loopbackPool.evictAll() }
    }

    private fun baseUrl(): String = "http://127.0.0.1:$port"

    private fun requestBuilder(path: String): Request.Builder {
        val builder = Request.Builder().url("${baseUrl()}$path")
        val sec = secret
        if (sec.isNotBlank()) {
            builder.header("Authorization", "Bearer $sec")
        }
        return builder
    }

    private fun requestBuilder(url: HttpUrl): Request.Builder {
        val builder = Request.Builder().url(url)
        val sec = secret
        if (sec.isNotBlank()) {
            builder.header("Authorization", "Bearer $sec")
        }
        return builder
    }

    suspend fun getVersion(): String? = withContext(Dispatchers.IO) {
        runCatching {
            client.newCall(requestBuilder("/version").get().build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val body = resp.body?.string() ?: return@use null
                val obj = json.decodeFromString<JsonObject>(body)
                (obj["version"] as? JsonPrimitive)?.contentOrNull
            }
        }.getOrNull()
    }

    suspend fun setMode(mode: RoutingMode): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val payload = buildJsonObject { put("mode", mode.wireValue) }
                .toString()
                .toRequestBody(mediaTypeJson)
            client.newCall(requestBuilder("/configs").patch(payload).build()).execute().use {
                it.isSuccessful
            }
        }.getOrDefault(false)
    }

    suspend fun getProxies(): Pair<List<ProxyGroup>, Map<String, ProxyNodeInfo>> =
        withContext(Dispatchers.IO) {
            runCatching<Pair<List<ProxyGroup>, Map<String, ProxyNodeInfo>>> {
                client.newCall(requestBuilder("/proxies").get().build()).execute().use { resp ->
                    if (!resp.isSuccessful) return@use emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()
                    val body = resp.body?.string() ?: return@use emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()
                    val root = json.decodeFromString<JsonObject>(body)
                    val proxiesObj = root["proxies"] as? JsonObject
                        ?: return@use emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()

                    val groupMap = LinkedHashMap<String, ProxyGroup>()
                    val nodes = mutableMapOf<String, ProxyNodeInfo>()
                    val groupTypes = setOf("Selector", "URLTest", "Fallback", "LoadBalance", "Relay")

                    for ((name, el) in proxiesObj) {
                        val obj = el as? JsonObject ?: continue
                        val type = (obj["type"] as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val all = (obj["all"] as? JsonArray)
                            ?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
                            ?.distinct()
                            ?: emptyList()
                        val now = (obj["now"] as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val udp = (obj["udp"] as? JsonPrimitive)?.booleanOrNull ?: false
                        val hidden = (obj["hidden"] as? JsonPrimitive)?.booleanOrNull ?: false
                        val icon = (obj["icon"] as? JsonPrimitive)?.contentOrNull
                            ?.trim()
                            ?.takeIf { it.isNotEmpty() }
                        val history = obj["history"] as? JsonArray
                        val delay = ((history?.lastOrNull() as? JsonObject)?.get("delay") as? JsonPrimitive)?.intOrNull

                        if (type in groupTypes || all.isNotEmpty()) {
                            groupMap[name] = ProxyGroup(
                                name = name,
                                type = type,
                                now = now,
                                all = all,
                                icon = icon,
                                hidden = hidden,
                            )
                        }
                        nodes[name] = ProxyNodeInfo(
                            name = name,
                            type = type,
                            udp = udp,
                            delay = delay,
                            icon = icon,
                        )
                    }

                    // Match Desktop `crates/qzyrium-core/src/api_client.rs`:
                    // Borrow `GLOBAL.all` order so proxy groups appear in exact profile config order.
                    val orderedGroups = mutableListOf<ProxyGroup>()
                    val globalGroup = groupMap.remove("GLOBAL")
                    if (globalGroup != null) {
                        for (name in globalGroup.all) {
                            groupMap.remove(name)?.let { orderedGroups.add(it) }
                        }
                    }
                    for (remaining in groupMap.values) {
                        orderedGroups.add(remaining)
                    }
                    if (globalGroup != null) {
                        orderedGroups.add(globalGroup)
                    }
                    orderedGroups.toList() to nodes.toMap()
                }
            }.getOrElse { emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>() }
        }

    suspend fun selectProxy(group: String, node: String): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val encGroup = encodePathSegment(group)
            val payload = buildJsonObject { put("name", node) }
                .toString()
                .toRequestBody(mediaTypeJson)
            client.newCall(requestBuilder("/proxies/$encGroup").put(payload).build()).execute().use {
                it.isSuccessful
            }
        }.getOrDefault(false)
    }

    suspend fun testNodeDelay(
        node: String,
        testUrl: String,
        timeoutMs: Int,
    ): Int? = withContext(Dispatchers.IO) {
        runCatching {
            val url = HttpUrl.Builder()
                .scheme("http")
                .host("127.0.0.1")
                .port(port)
                .addPathSegment("proxies")
                .addPathSegment(node)
                .addPathSegment("delay")
                .addQueryParameter("url", testUrl)
                .addQueryParameter("timeout", timeoutMs.toString())
                .build()
            client.newCall(requestBuilder(url).get().build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val body = resp.body?.string() ?: return@use null
                val obj = json.decodeFromString<JsonObject>(body)
                (obj["delay"] as? JsonPrimitive)?.intOrNull
            }
        }.getOrNull()
    }

    suspend fun testGroupDelay(
        group: String,
        testUrl: String,
        timeoutMs: Int,
    ): Map<String, Int> = withContext(Dispatchers.IO) {
        runCatching {
            val url = HttpUrl.Builder()
                .scheme("http")
                .host("127.0.0.1")
                .port(port)
                .addPathSegment("group")
                .addPathSegment(group)
                .addPathSegment("delay")
                .addQueryParameter("url", testUrl)
                .addQueryParameter("timeout", timeoutMs.toString())
                .build()
            groupDelayClient.newCall(requestBuilder(url).get().build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyMap()
                val body = resp.body?.string() ?: return@use emptyMap()
                val obj = json.decodeFromString<JsonObject>(body)
                obj.mapNotNull { (k, v) ->
                    (v as? JsonPrimitive)?.intOrNull?.let { k to it }
                }.toMap()
            }
        }.getOrElse { emptyMap() }
    }

    suspend fun getRules(): List<RuleEntry> = withContext(Dispatchers.IO) {
        runCatching {
            client.newCall(requestBuilder("/rules").get().build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyList()
                val body = resp.body?.string() ?: return@use emptyList()
                val root = json.decodeFromString<JsonObject>(body)
                val arr = root["rules"] as? JsonArray ?: return@use emptyList()
                arr.mapNotNull { el ->
                    val o = el as? JsonObject ?: return@mapNotNull null
                    RuleEntry(
                        type = (o["type"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                        payload = (o["payload"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                        proxy = (o["proxy"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                    )
                }
            }
        }.getOrElse { emptyList() }
    }

    suspend fun getTrafficTotals(): Pair<Long, Long>? =
        withContext(Dispatchers.IO) {
            runCatching {
                client.newCall(requestBuilder("/connections").get().build()).execute().use { resp ->
                    if (!resp.isSuccessful) return@use null
                    val body = resp.body?.string() ?: return@use null
                    val root = json.decodeFromString<JsonObject>(body)
                    val dlTotal = (root["downloadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
                    val ulTotal = (root["uploadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
                    dlTotal to ulTotal
                }
            }.getOrNull()
        }

    suspend fun getConnections(): Triple<Long, Long, List<ConnectionEntry>> =
        withContext(Dispatchers.IO) {
            runCatching {
                client.newCall(requestBuilder("/connections").get().build()).execute().use { resp ->
                    if (!resp.isSuccessful) return@use Triple(0L, 0L, emptyList())
                    val body = resp.body?.string() ?: return@use Triple(0L, 0L, emptyList())
                    val root = json.decodeFromString<JsonObject>(body)
                    val dlTotal = (root["downloadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
                    val ulTotal = (root["uploadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
                    val arr = root["connections"] as? JsonArray ?: return@use Triple(dlTotal, ulTotal, emptyList())
                    val items = arr.mapNotNull { el ->
                        val o = el as? JsonObject ?: return@mapNotNull null
                        val meta = o["metadata"] as? JsonObject
                        val host = (meta?.get("host") as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val destIp = (meta?.get("destinationIP") as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val destPort = (meta?.get("destinationPort") as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val network = (meta?.get("network") as? JsonPrimitive)?.contentOrNull ?: "tcp"
                        val ruleType = (o["rule"] as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val rulePayload = (o["rulePayload"] as? JsonPrimitive)?.contentOrNull.orEmpty()
                        val rule = if (rulePayload.isNotBlank()) "$ruleType($rulePayload)" else ruleType
                        val chains = (o["chains"] as? JsonArray)?.mapNotNull { c ->
                            (c as? JsonPrimitive)?.contentOrNull
                        } ?: emptyList()
                        ConnectionEntry(
                            id = (o["id"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                            host = host.ifBlank { destIp },
                            destinationIp = destIp,
                            destinationPort = destPort,
                            network = network,
                            rule = rule,
                            chains = chains,
                            download = (o["download"] as? JsonPrimitive)?.longOrNull ?: 0L,
                            upload = (o["upload"] as? JsonPrimitive)?.longOrNull ?: 0L,
                        )
                    }
                    Triple(dlTotal, ulTotal, items)
                }
            }.getOrElse { Triple(0L, 0L, emptyList()) }
        }

    suspend fun closeConnection(id: String) = withContext(Dispatchers.IO) {
        runCatching {
            val enc = encodePathSegment(id)
            client.newCall(requestBuilder("/connections/$enc").delete().build()).execute().close()
        }
    }

    suspend fun closeAllConnections() = withContext(Dispatchers.IO) {
        runCatching {
            client.newCall(requestBuilder("/connections").delete().build()).execute().close()
        }
    }

    fun openTrafficStream(
        onSample: (WebSocket, TrafficSample) -> Unit,
        onClosed: (WebSocket) -> Unit = {},
    ): WebSocket {
        val urlBuilder = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("traffic")
        val sec = secret
        if (sec.isNotBlank()) {
            urlBuilder.addQueryParameter("token", sec)
        }
        val req = Request.Builder().url(urlBuilder.build()).build()
        return client.newWebSocket(req, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                runCatching {
                    onSample(webSocket, json.decodeFromString<TrafficSample>(text))
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                onClosed(webSocket)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                onClosed(webSocket)
            }
        })
    }

    private fun encodePathSegment(segment: String): String =
        URLEncoder.encode(segment, "UTF-8").replace("+", "%20")
}
