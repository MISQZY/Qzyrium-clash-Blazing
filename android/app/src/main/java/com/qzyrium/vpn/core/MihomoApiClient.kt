package com.qzyrium.vpn.core

import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.ProxyProviderInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.RuleProviderInfo
import com.qzyrium.vpn.data.TrafficSample
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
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
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.TimeUnit

/**
 * Mihomo Clash External Controller REST + WebSocket client.
 */
class MihomoApiClient(
    @Volatile var port: Int = 9095,
    @Volatile var secret: String = NetworkClients.sessionControllerSecret,
) {
    companion object {
        @Serializable
        private data class ConnectionsChainsEnvelope(
            val connections: List<ConnectionChainOnly>? = null,
        )

        @Serializable
        private data class ConnectionChainOnly(
            val chains: List<String>? = null,
        )

        /**
         * Lightweight streaming parser for `/connections` that skips all metadata fields and
         * allocates only each connection's non-empty `chains` list.
         */
        internal fun parseConnectionChainsJson(body: String): List<List<String>> {
            val envelope = JsonFormats.Default.decodeFromString<ConnectionsChainsEnvelope>(body)
            val conns = envelope.connections ?: return emptyList()
            val out = ArrayList<List<String>>(conns.size)
            for (conn in conns) {
                val chains = conn.chains
                if (!chains.isNullOrEmpty()) {
                    out.add(chains)
                }
            }
            return out
        }
    }

    private val json get() = JsonFormats.Default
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

    private fun Request.Builder.withAuth(): Request.Builder {
        val sec = secret
        if (sec.isNotBlank()) {
            header("Authorization", "Bearer $sec")
        }
        return this
    }

    private fun requestBuilder(path: String): Request.Builder =
        Request.Builder().url("${baseUrl()}$path").withAuth()

    private fun requestBuilder(url: HttpUrl): Request.Builder =
        Request.Builder().url(url).withAuth()

    private fun delayUrl(prefix: String, target: String, testUrl: String, timeoutMs: Int): HttpUrl =
        HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment(prefix)
            .addPathSegment(target)
            .addPathSegment("delay")
            .addQueryParameter("url", testUrl)
            .addQueryParameter("timeout", timeoutMs.toString())
            .build()

    private suspend fun <T> executeRequest(
        request: Request,
        default: T,
        httpClient: OkHttpClient = client,
        handle: (Response) -> T,
    ): T = withContext(Dispatchers.IO) {
        try {
            httpClient.newCall(request).awaitResponse().use(handle)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            default
        }
    }

    private suspend fun <T> executeJson(
        request: Request,
        default: T,
        httpClient: OkHttpClient = client,
        parse: (JsonObject) -> T,
    ): T = executeRequest(request, default, httpClient) { resp ->
        if (!resp.isSuccessful) return@executeRequest default
        val body = resp.body?.string() ?: return@executeRequest default
        parse(json.decodeFromString<JsonObject>(body))
    }

    private suspend fun executeSuccess(
        request: Request,
        httpClient: OkHttpClient = client,
    ): Boolean = executeRequest(request, false, httpClient) { it.isSuccessful }

    suspend fun getVersion(): String? = executeJson(
        request = requestBuilder("/version").get().build(),
        default = null,
    ) { obj ->
        (obj["version"] as? JsonPrimitive)?.contentOrNull
    }

    suspend fun setMode(mode: RoutingMode): Boolean {
        val payload = buildJsonObject { put("mode", mode.wireValue) }
            .toString()
            .toRequestBody(mediaTypeJson)
        return executeSuccess(requestBuilder("/configs").patch(payload).build())
    }

    suspend fun getProxies(): Pair<List<ProxyGroup>, Map<String, ProxyNodeInfo>> = executeJson(
        request = requestBuilder("/proxies").get().build(),
        default = emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>(),
    ) { root ->
        val proxiesObj = root["proxies"] as? JsonObject
            ?: return@executeJson emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()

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

    suspend fun selectProxy(group: String, node: String): Boolean {
        val url = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("proxies")
            .addPathSegment(group)
            .build()
        val payload = buildJsonObject { put("name", node) }
            .toString()
            .toRequestBody(mediaTypeJson)
        return executeSuccess(requestBuilder(url).put(payload).build())
    }

    suspend fun testNodeDelay(
        node: String,
        testUrl: String,
        timeoutMs: Int,
    ): Int? = executeJson(
        request = requestBuilder(delayUrl("proxies", node, testUrl, timeoutMs)).get().build(),
        default = null,
    ) { obj ->
        (obj["delay"] as? JsonPrimitive)?.intOrNull
    }

    suspend fun testGroupDelay(
        group: String,
        testUrl: String,
        timeoutMs: Int,
    ): Map<String, Int> = executeJson(
        request = requestBuilder(delayUrl("group", group, testUrl, timeoutMs)).get().build(),
        default = emptyMap(),
        httpClient = groupDelayClient,
    ) { obj ->
        obj.mapNotNull { (k, v) ->
            (v as? JsonPrimitive)?.intOrNull?.let { k to it }
        }.toMap()
    }

    suspend fun getRules(): List<RuleEntry> = executeJson(
        request = requestBuilder("/rules").get().build(),
        default = emptyList(),
    ) { root ->
        val arr = root["rules"] as? JsonArray ?: return@executeJson emptyList()
        arr.mapNotNull { el ->
            val o = el as? JsonObject ?: return@mapNotNull null
            RuleEntry(
                type = (o["type"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                payload = (o["payload"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                proxy = (o["proxy"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
            )
        }
    }

    suspend fun getProxyProviders(): List<ProxyProviderInfo> = executeJson(
        request = requestBuilder("/providers/proxies").get().build(),
        default = emptyList(),
    ) { root ->
        val providersObj = root["providers"] as? JsonObject ?: return@executeJson emptyList()
        providersObj.entries.mapNotNull { (name, el) ->
            val o = el as? JsonObject ?: return@mapNotNull null
            val vehicleType = (o["vehicleType"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
                .ifEmpty { "Compatible" }
            if (vehicleType.equals("Compatible", ignoreCase = true)) {
                return@mapNotNull null
            }
            val proxyCount = (o["proxies"] as? JsonArray)?.size ?: 0
            val updatedAt = (o["updatedAt"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
            ProxyProviderInfo(
                name = name,
                vehicleType = vehicleType,
                proxyCount = proxyCount,
                updatedAt = updatedAt,
            )
        }.sortedBy { it.name.lowercase() }
    }

    suspend fun refreshProxyProvider(name: String): Boolean {
        val url = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("providers")
            .addPathSegment("proxies")
            .addPathSegment(name)
            .build()
        val emptyBody = ByteArray(0).toRequestBody(null)
        return executeSuccess(
            request = requestBuilder(url).put(emptyBody).build(),
            httpClient = groupDelayClient,
        )
    }

    suspend fun getRuleProviders(): List<RuleProviderInfo> = executeJson(
        request = requestBuilder("/providers/rules").get().build(),
        default = emptyList(),
    ) { root ->
        val providersObj = root["providers"] as? JsonObject ?: return@executeJson emptyList()
        providersObj.entries.mapNotNull { (name, el) ->
            val o = el as? JsonObject ?: return@mapNotNull null
            val vehicleType = (o["vehicleType"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
                .ifEmpty { "File" }
            val behavior = (o["behavior"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
            val ruleCount = (o["ruleCount"] as? JsonPrimitive)?.intOrNull ?: 0
            val updatedAt = (o["updatedAt"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
            RuleProviderInfo(
                name = name,
                vehicleType = vehicleType,
                behavior = behavior,
                ruleCount = ruleCount,
                updatedAt = updatedAt,
            )
        }.sortedBy { it.name.lowercase() }
    }

    suspend fun refreshRuleProvider(name: String): Boolean {
        val url = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("providers")
            .addPathSegment("rules")
            .addPathSegment(name)
            .build()
        val emptyBody = ByteArray(0).toRequestBody(null)
        return executeSuccess(
            request = requestBuilder(url).put(emptyBody).build(),
            httpClient = groupDelayClient,
        )
    }

    suspend fun getTrafficTotals(): Pair<Long, Long>? = executeJson(
        request = requestBuilder("/connections").get().build(),
        default = null,
    ) { root ->
        val dlTotal = (root["downloadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
        val ulTotal = (root["uploadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
        dlTotal to ulTotal
    }

    /**
     * Lightweight `/connections` query that extracts only each connection's `chains` array
     * without allocating full [ConnectionEntry] metadata objects or a full JSON DOM tree.
     */
    suspend fun getConnectionChains(
        port: Int = this.port,
        secret: String = this.secret,
    ): List<List<String>> {
        val reqBuilder = Request.Builder()
            .url("http://127.0.0.1:$port/connections")
            .get()
        if (secret.isNotBlank()) {
            reqBuilder.header("Authorization", "Bearer $secret")
        }
        return executeRequest(reqBuilder.build(), default = emptyList()) { resp ->
            if (!resp.isSuccessful) return@executeRequest emptyList()
            val body = resp.body?.string() ?: return@executeRequest emptyList()
            parseConnectionChainsJson(body)
        }
    }

    suspend fun getConnections(): Triple<Long, Long, List<ConnectionEntry>> = executeJson(
        request = requestBuilder("/connections").get().build(),
        default = Triple(0L, 0L, emptyList()),
    ) { root ->
        val dlTotal = (root["downloadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
        val ulTotal = (root["uploadTotal"] as? JsonPrimitive)?.longOrNull ?: 0L
        val arr = root["connections"] as? JsonArray ?: return@executeJson Triple(dlTotal, ulTotal, emptyList())
        val items = arr.mapNotNull { el ->
            val o = el as? JsonObject ?: return@mapNotNull null
            val meta = o["metadata"] as? JsonObject
            val host = (meta?.get("host") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val destIp = (meta?.get("destinationIP") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val destPort = (meta?.get("destinationPort") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val sourceIp = (meta?.get("sourceIP") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val sourcePort = (meta?.get("sourcePort") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val network = (meta?.get("network") as? JsonPrimitive)?.contentOrNull ?: "tcp"
            val connType = (meta?.get("type") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val process = (meta?.get("processPath") as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
                ?: (meta?.get("process") as? JsonPrimitive)?.contentOrNull.orEmpty()
            val ruleType = (o["rule"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val rulePayload = (o["rulePayload"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val rule = if (rulePayload.isNotBlank()) "$ruleType($rulePayload)" else ruleType
            val startTime = (o["start"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            val chains = (o["chains"] as? JsonArray)?.mapNotNull { c ->
                (c as? JsonPrimitive)?.contentOrNull
            } ?: emptyList()
            ConnectionEntry(
                id = (o["id"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                host = host.ifBlank { destIp },
                destinationIp = destIp,
                destinationPort = destPort,
                sourceIp = sourceIp,
                sourcePort = sourcePort,
                network = network,
                connType = connType,
                process = process,
                rule = rule,
                ruleName = ruleType,
                rulePayload = rulePayload,
                startTime = startTime,
                chains = chains,
                download = (o["download"] as? JsonPrimitive)?.longOrNull ?: 0L,
                upload = (o["upload"] as? JsonPrimitive)?.longOrNull ?: 0L,
            )
        }
        Triple(dlTotal, ulTotal, items)
    }

    suspend fun closeConnection(id: String) {
        val url = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("connections")
            .addPathSegment(id)
            .build()
        executeRequest(requestBuilder(url).delete().build(), default = Unit) {}
    }

    suspend fun closeAllConnections() {
        executeRequest(requestBuilder("/connections").delete().build(), default = Unit) {}
    }

    fun openTrafficStream(
        onSample: (WebSocket, TrafficSample) -> Unit,
        onClosed: (WebSocket) -> Unit = {},
    ): WebSocket {
        val url = HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .addPathSegment("traffic")
            .build()
        val req = requestBuilder(url).build()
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
}
