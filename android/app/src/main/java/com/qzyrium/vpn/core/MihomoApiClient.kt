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
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromStream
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
import java.io.InputStream
import java.util.concurrent.TimeUnit

/**
 * Mihomo Clash External Controller REST + WebSocket client.
 */
class MihomoApiClient(
    port: Int = AppConstants.DEFAULT_CONTROLLER_PORT,
    secret: String = NetworkClients.sessionControllerSecret,
) {
    private data class EndpointConfig(val port: Int, val secret: String)

    @Volatile
    private var endpoint: EndpointConfig = EndpointConfig(port, secret)

    var port: Int
        get() = endpoint.port
        set(value) = synchronized(this) {
            endpoint = endpoint.copy(port = value)
        }

    var secret: String
        get() = endpoint.secret
        set(value) = synchronized(this) {
            endpoint = endpoint.copy(secret = value)
        }

    companion object {
        private const val TAG = "MihomoApiClient"
        private const val MAX_JSON_RESPONSE_BYTES = 16L * 1024L * 1024L
        private const val MAX_CONNECTIONS_SNAPSHOT = 2_000
        private const val MAX_LIVE_RULES = 50_000

        private class BoundedInputStream(
            private val delegate: InputStream,
            private val maxBytes: Long,
        ) : InputStream() {
            private var remaining: Long = maxBytes

            override fun read(): Int {
                val b = delegate.read()
                if (b == -1) return -1
                if (remaining <= 0L) throw java.io.IOException("Response exceeded $maxBytes bytes")
                remaining--
                return b
            }

            override fun read(b: ByteArray, off: Int, len: Int): Int {
                if (len == 0) return 0
                if (remaining <= 0L) {
                    val probe = delegate.read()
                    if (probe == -1) return -1
                    throw java.io.IOException("Response exceeded $maxBytes bytes")
                }
                val toRead = minOf(len.toLong(), remaining).toInt()
                val n = delegate.read(b, off, toRead)
                if (n > 0) remaining -= n.toLong()
                return n
            }

            override fun close() = delegate.close()
        }

        @Serializable
        private data class ProxyHistoryWire(val delay: Int? = null)

        @Serializable
        private data class ProxyEntryWire(
            val type: String = "",
            val all: List<String>? = null,
            val now: String = "",
            val fixed: String? = null,
            val udp: Boolean = false,
            val hidden: Boolean = false,
            val icon: String? = null,
            val testUrl: String? = null,
            val expectedStatus: String? = null,
            val history: List<ProxyHistoryWire>? = null,
        )

        @Serializable
        private data class ProxiesEnvelope(
            val proxies: Map<String, ProxyEntryWire>? = null,
        )

        @Serializable
        private data class RuleItemWire(
            val type: String = "",
            val payload: String = "",
            val proxy: String = "",
        )

        @Serializable
        private data class RulesEnvelope(
            val rules: List<RuleItemWire>? = null,
        )
        @Serializable
        private data class ConnectionsTotalsEnvelope(
            val downloadTotal: Long = 0L,
            val uploadTotal: Long = 0L,
        )

        @Serializable
        private data class ConnectionsChainsEnvelope(
            val connections: List<ConnectionChainOnly>? = null,
        )

        @Serializable
        private data class ConnectionChainOnly(
            val chains: List<String>? = null,
        )

        @Serializable
        private data class ConnectionMetadataWire(
            val host: String = "",
            val destinationIP: String = "",
            val destinationPort: String = "",
            val sourceIP: String = "",
            val sourcePort: String = "",
            val network: String = "tcp",
            val type: String = "",
            val processPath: String = "",
            val process: String = "",
        )

        @Serializable
        private data class ConnectionItemWire(
            val id: String = "",
            val metadata: ConnectionMetadataWire? = null,
            val rule: String = "",
            val rulePayload: String = "",
            val start: String = "",
            val chains: List<String> = emptyList(),
            val download: Long = 0L,
            val upload: Long = 0L,
        )

        @Serializable
        private data class ConnectionsSnapshotEnvelope(
            val downloadTotal: Long = 0L,
            val uploadTotal: Long = 0L,
            val connections: List<ConnectionItemWire>? = null,
        )

        @OptIn(ExperimentalSerializationApi::class)
        internal fun parseTrafficTotalsStream(input: InputStream): Pair<Long, Long> {
            val env = JsonFormats.Default.decodeFromStream<ConnectionsTotalsEnvelope>(
                BoundedInputStream(input, MAX_JSON_RESPONSE_BYTES),
            )
            return env.downloadTotal to env.uploadTotal
        }

        private fun extractNonEmptyChains(conns: List<ConnectionChainOnly>?): List<List<String>> {
            if (conns.isNullOrEmpty()) return emptyList()
            val out = ArrayList<List<String>>(conns.size)
            for (conn in conns) {
                val chains = conn.chains
                if (!chains.isNullOrEmpty()) {
                    out.add(chains)
                }
            }
            return out
        }

        /**
         * Lightweight streaming parser for `/connections` that skips all metadata fields and
         * allocates only each connection's non-empty `chains` list.
         */
        @OptIn(ExperimentalSerializationApi::class)
        internal fun parseConnectionChainsStream(input: InputStream): List<List<String>> {
            val envelope = JsonFormats.Default.decodeFromStream<ConnectionsChainsEnvelope>(
                BoundedInputStream(input, MAX_JSON_RESPONSE_BYTES),
            )
            return extractNonEmptyChains(envelope.connections)
        }

        internal fun parseConnectionChainsJson(body: String): List<List<String>> {
            val envelope = JsonFormats.Default.decodeFromString<ConnectionsChainsEnvelope>(body)
            return extractNonEmptyChains(envelope.connections)
        }

        @Serializable
        private data class TunConfigStateWire(val enable: Boolean = false)

        @Serializable
        private data class ConfigsTunEnvelope(val tun: TunConfigStateWire? = null)

        @OptIn(ExperimentalSerializationApi::class)
        internal fun parseTunEnabledStream(input: InputStream): Boolean =
            JsonFormats.Default.decodeFromStream<ConfigsTunEnvelope>(
                BoundedInputStream(input, MAX_JSON_RESPONSE_BYTES),
            ).tun?.enable == true

        internal fun parseTunEnabledJson(body: String): Boolean =
            JsonFormats.Default.decodeFromString<ConfigsTunEnvelope>(body).tun?.enable == true

        @OptIn(ExperimentalSerializationApi::class)
        internal fun parseConnectionsSnapshotStream(
            input: InputStream,
        ): Triple<Long, Long, List<ConnectionEntry>> {
            val root = JsonFormats.Default.decodeFromStream<ConnectionsSnapshotEnvelope>(
                BoundedInputStream(input, MAX_JSON_RESPONSE_BYTES),
            )
            val arr = root.connections ?: return Triple(root.downloadTotal, root.uploadTotal, emptyList())
            val cap = minOf(arr.size, MAX_CONNECTIONS_SNAPSHOT)
            val items = ArrayList<ConnectionEntry>(cap)
            for (o in arr) {
                if (items.size >= MAX_CONNECTIONS_SNAPSHOT) break
                val meta = o.metadata
                val destIp = meta?.destinationIP.orEmpty()
                val host = meta?.host.orEmpty().ifBlank { destIp }
                val process = meta?.processPath?.takeIf { it.isNotBlank() } ?: meta?.process.orEmpty()
                val ruleType = o.rule
                val rulePayload = o.rulePayload
                val rule = if (rulePayload.isNotBlank()) "$ruleType($rulePayload)" else ruleType
                items.add(
                    ConnectionEntry(
                        id = o.id,
                        host = host,
                        destinationIp = destIp,
                        destinationPort = meta?.destinationPort.orEmpty(),
                        sourceIp = meta?.sourceIP.orEmpty(),
                        sourcePort = meta?.sourcePort.orEmpty(),
                        network = meta?.network?.ifBlank { "tcp" } ?: "tcp",
                        connType = meta?.type.orEmpty(),
                        process = process,
                        rule = rule,
                        ruleName = ruleType,
                        rulePayload = rulePayload,
                        startTime = o.start,
                        chains = o.chains,
                        download = o.download,
                        upload = o.upload,
                    ),
                )
            }
            return Triple(root.downloadTotal, root.uploadTotal, items)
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

    suspend fun isTunEnabled(): Boolean? {
        val req = requestBuilder("configs").get().build()
        return executeRequest(req, null) { resp ->
            if (!resp.isSuccessful) {
                null
            } else {
                resp.body?.byteStream()?.let { stream ->
                    runCatching { parseTunEnabledStream(stream) }.getOrNull()
                }
            }
        }
    }

    fun evictIdleConnections() {
        runCatching { loopbackPool.evictAll() }
    }

    private fun loopbackUrl(port: Int, vararg segments: String): HttpUrl =
        HttpUrl.Builder()
            .scheme("http")
            .host("127.0.0.1")
            .port(port)
            .apply { segments.forEach(::addPathSegment) }
            .build()

    private fun Request.Builder.withAuth(secret: String = endpoint.secret): Request.Builder {
        require(secret.isNotBlank()) { "Mihomo controller secret must not be blank" }
        header("Authorization", "Bearer $secret")
        return this
    }

    private fun requestBuilder(url: HttpUrl, secret: String = endpoint.secret): Request.Builder =
        Request.Builder().url(url).withAuth(secret)

    private fun requestBuilder(vararg segments: String): Request.Builder {
        val cfg = endpoint
        return requestBuilder(loopbackUrl(cfg.port, *segments), cfg.secret)
    }

    private fun delayUrl(
        prefix: String,
        target: String,
        testUrl: String,
        timeoutMs: Int,
        expectedStatus: String? = null,
    ): HttpUrl =
        loopbackUrl(endpoint.port, prefix, target, "delay").newBuilder()
            .addQueryParameter("url", testUrl)
            .addQueryParameter("timeout", timeoutMs.toString())
            .apply {
                val expected = expectedStatus?.trim()?.takeIf { it.isNotEmpty() }
                if (expected != null) {
                    addQueryParameter("expected", expected)
                }
            }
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
        val bodyBytes = resp.body?.byteStream()?.use { stream ->
            FileIoUtils.readBytesBounded(stream, MAX_JSON_RESPONSE_BYTES)
        } ?: return@executeRequest default
        parse(json.decodeFromString<JsonObject>(bodyBytes.toString(Charsets.UTF_8)))
    }

    private suspend fun executeSuccess(
        request: Request,
        httpClient: OkHttpClient = client,
    ): Boolean = executeRequest(request, false, httpClient) { it.isSuccessful }

    suspend fun getVersion(): String? = executeJson(
        request = requestBuilder("version").get().build(),
        default = null,
    ) { obj ->
        (obj["version"] as? JsonPrimitive)?.contentOrNull
    }

    suspend fun setMode(mode: RoutingMode): Boolean {
        val payload = buildJsonObject { put("mode", mode.wireValue) }
            .toString()
            .toRequestBody(mediaTypeJson)
        return executeSuccess(requestBuilder("configs").patch(payload).build())
    }

    @OptIn(ExperimentalSerializationApi::class)
    suspend fun getProxies(): Pair<List<ProxyGroup>, Map<String, ProxyNodeInfo>> = executeRequest(
        request = requestBuilder("proxies").get().build(),
        default = emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>(),
    ) { resp ->
        if (!resp.isSuccessful) return@executeRequest emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()
        val proxiesObj = resp.body?.byteStream()?.use { stream ->
            json.decodeFromStream<ProxiesEnvelope>(BoundedInputStream(stream, MAX_JSON_RESPONSE_BYTES)).proxies
        } ?: return@executeRequest emptyList<ProxyGroup>() to emptyMap<String, ProxyNodeInfo>()

        val groupMap = LinkedHashMap<String, ProxyGroup>()
        val nodes = mutableMapOf<String, ProxyNodeInfo>()
        val groupTypes = setOf("Selector", "URLTest", "Fallback", "LoadBalance", "Relay", "Smart")

        for ((name, obj) in proxiesObj) {
            val type = obj.type
            val all = obj.all?.distinct() ?: emptyList()
            val now = obj.now
            val fixed = obj.fixed?.trim()?.takeIf { it.isNotEmpty() }
            val udp = obj.udp
            val hidden = obj.hidden
            val icon = obj.icon?.trim()?.takeIf { it.isNotEmpty() }
            val testUrl = obj.testUrl?.trim()?.takeIf { it.isNotEmpty() }
            val expectedStatus = obj.expectedStatus?.trim()?.takeIf { it.isNotEmpty() }
            val delay = obj.history?.lastOrNull()?.delay

            if (type in groupTypes || all.isNotEmpty()) {
                groupMap[name] = ProxyGroup(
                    name = name,
                    type = type,
                    now = now,
                    fixed = fixed,
                    all = all,
                    icon = icon,
                    hidden = hidden,
                    testUrl = testUrl,
                    expectedStatus = expectedStatus,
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
        val payload = buildJsonObject { put("name", node) }
            .toString()
            .toRequestBody(mediaTypeJson)
        return executeSuccess(requestBuilder("proxies", group).put(payload).build())
    }

    /**
     * Clear a manual `fixed` override on a `Fallback` or `URLTest` group (`DELETE /proxies/{group}`)
     * so Mihomo resumes automatic selection.
     */
    suspend fun clearFixedProxy(group: String): Boolean =
        executeSuccess(requestBuilder("proxies", group).delete().build())

    suspend fun testNodeDelay(
        node: String,
        testUrl: String,
        timeoutMs: Int,
        expectedStatus: String? = null,
    ): Int? = executeJson(
        request = requestBuilder(delayUrl("proxies", node, testUrl, timeoutMs, expectedStatus)).get().build(),
        default = null,
        httpClient = groupDelayClient,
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

    @OptIn(ExperimentalSerializationApi::class)
    suspend fun getRules(): List<RuleEntry> = executeRequest(
        request = requestBuilder("rules").get().build(),
        default = emptyList(),
    ) { resp ->
        if (!resp.isSuccessful) return@executeRequest emptyList()
        val arr = resp.body?.byteStream()?.use { stream ->
            json.decodeFromStream<RulesEnvelope>(BoundedInputStream(stream, MAX_JSON_RESPONSE_BYTES)).rules
        } ?: return@executeRequest emptyList()
        val cap = minOf(arr.size, MAX_LIVE_RULES)
        val out = ArrayList<RuleEntry>(cap)
        for (o in arr) {
            if (out.size >= MAX_LIVE_RULES) break
            out.add(RuleEntry(type = o.type, payload = o.payload, proxy = o.proxy))
        }
        out
    }

    private suspend fun putProvider(
        port: Int,
        secret: String,
        kind: String,
        name: String,
    ): Boolean {
        val url = loopbackUrl(port, "providers", kind, name)
        val emptyBody = ByteArray(0).toRequestBody(null)
        return executeSuccess(
            request = requestBuilder(url, secret).put(emptyBody).build(),
            httpClient = groupDelayClient,
        )
    }

    suspend fun getProxyProviders(): List<ProxyProviderInfo> = executeJson(
        request = requestBuilder("providers", "proxies").get().build(),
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
        val cfg = endpoint
        return putProvider(cfg.port, cfg.secret, "proxies", name)
    }

    suspend fun getRuleProviders(): List<RuleProviderInfo> = executeJson(
        request = requestBuilder("providers", "rules").get().build(),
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
        val cfg = endpoint
        return putProvider(cfg.port, cfg.secret, "rules", name)
    }

    suspend fun getTrafficTotals(): Pair<Long, Long>? = executeRequest(
        request = requestBuilder("connections").get().build(),
        default = null,
    ) { resp ->
        if (!resp.isSuccessful) return@executeRequest null
        resp.body?.byteStream()?.use(::parseTrafficTotalsStream)
    }

    /**
     * Lightweight `/connections` query that streams directly from the socket and extracts only
     * each connection's `chains` array without buffering the full response String or DOM tree.
     */
    suspend fun getConnectionChains(
        port: Int = this.port,
        secret: String = this.secret,
    ): List<List<String>> {
        val request = requestBuilder(loopbackUrl(port, "connections"), secret).get().build()
        return executeRequest(request, default = emptyList()) { resp ->
            if (!resp.isSuccessful) return@executeRequest emptyList()
            resp.body?.byteStream()?.use(::parseConnectionChainsStream) ?: emptyList()
        }
    }

    suspend fun getConnections(): Triple<Long, Long, List<ConnectionEntry>> = executeRequest(
        request = requestBuilder("connections").get().build(),
        default = Triple(0L, 0L, emptyList()),
    ) { resp ->
        if (!resp.isSuccessful) return@executeRequest Triple(0L, 0L, emptyList())
        resp.body?.byteStream()?.use(::parseConnectionsSnapshotStream)
            ?: Triple(0L, 0L, emptyList())
    }

    suspend fun closeConnection(id: String) {
        executeRequest(requestBuilder("connections", id).delete().build(), default = Unit) {}
    }

    suspend fun closeAllConnections() {
        executeRequest(requestBuilder("connections").delete().build(), default = Unit) {}
    }

    fun openTrafficStream(
        onSample: (WebSocket, TrafficSample) -> Unit,
        onClosed: (WebSocket) -> Unit = {},
    ): WebSocket {
        val req = requestBuilder("traffic").build()
        return client.newWebSocket(req, object : WebSocketListener() {
            override fun onMessage(webSocket: WebSocket, text: String) {
                runCatching {
                    onSample(webSocket, json.decodeFromString<TrafficSample>(text))
                }.onFailure { err ->
                    android.util.Log.w(TAG, "Failed to parse traffic sample: ${err.message}")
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
