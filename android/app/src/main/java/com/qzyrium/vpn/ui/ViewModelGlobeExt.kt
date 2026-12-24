package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.SafeHttpRedirects
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.core.SsrfBlockedException
import com.qzyrium.vpn.core.awaitResponse
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import java.net.Proxy
import java.util.Locale
import java.util.TimeZone
import java.util.concurrent.TimeUnit

private const val MAX_ORIGIN_BODY_BYTES = 256L * 1024L

private val directOriginHttpClient: OkHttpClient by lazy {
    NetworkClients.sharedHttpClient.newBuilder()
        .proxy(Proxy.NO_PROXY)
        .followRedirects(false)
        .followSslRedirects(false)
        .dns(SafeImageLoader.safeDns)
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(10, TimeUnit.SECONDS)
        .callTimeout(12, TimeUnit.SECONDS)
        .build()
}

private const val KEY_ORIGIN_JSON = "cached_origin_json"
private const val KEY_ORIGIN_TS_MS = "cached_origin_ts_ms"
private const val ORIGIN_CACHE_TTL_MS = 6L * 60L * 60L * 1000L

internal fun QzyriumViewModel.fallbackCountryCode(): String {
    val tz = TimeZone.getDefault().id
    val fromTz = when {
        tz.startsWith("Europe/Moscow") || tz.startsWith("Europe/Samara") ||
            tz.startsWith("Europe/Kaliningrad") || tz.startsWith("Asia/Yekaterinburg") ||
            tz.startsWith("Asia/Novosibirsk") || tz.startsWith("Asia/Vladivostok") ||
            tz.startsWith("Asia/Krasnoyarsk") || tz.startsWith("Asia/Irkutsk") -> "RU"
        tz.startsWith("Europe/Kiev") || tz.startsWith("Europe/Kyiv") -> "UA"
        tz.startsWith("Europe/Minsk") -> "BY"
        tz.startsWith("Asia/Almaty") -> "KZ"
        tz.startsWith("Europe/Berlin") -> "DE"
        tz.startsWith("Europe/Amsterdam") -> "NL"
        tz.startsWith("Europe/London") -> "GB"
        tz.startsWith("Europe/Paris") -> "FR"
        tz.startsWith("Europe/Warsaw") -> "PL"
        tz.startsWith("Europe/Helsinki") -> "FI"
        tz.startsWith("Europe/Istanbul") -> "TR"
        tz.startsWith("America/New_York") || tz.startsWith("America/Chicago") ||
            tz.startsWith("America/Los_Angeles") || tz.startsWith("America/Denver") -> "US"
        else -> null
    }
    if (fromTz != null) return fromTz
    val localeCountry = Locale.getDefault().country.trim().uppercase(Locale.US)
    if (localeCountry.length == 2) return localeCountry
    return if (isRu()) "RU" else "DE"
}

internal fun QzyriumViewModel.fetchDirectOriginIfNeeded() {
    if (globeOriginFetched || _uiState.value.vpn.state.isActive) return
    globeOriginFetched = true
    viewModelScope.launch(Dispatchers.IO) {
        val prefs = cachePrefs
        val cachedTs = prefs.getLong(KEY_ORIGIN_TS_MS, 0L)
        val cachedRaw = prefs.getString(KEY_ORIGIN_JSON, null)
        val cachedPoint = if (!cachedRaw.isNullOrBlank() && System.currentTimeMillis() - cachedTs < ORIGIN_CACHE_TTL_MS) {
            runCatching { json.decodeFromString<GlobePoint>(cachedRaw) }.getOrNull()
        } else {
            null
        }
        val point = cachedPoint ?: run {
            if (_uiState.value.vpn.state.isActive) return@run null
            val fresh = (if (NativeCore.isLoaded) NativeCore.safeFetchDirectOrigin() else null)
                ?: fetchOriginFromEndpoints(originFallback = str(com.qzyrium.vpn.R.string.globe_origin_default))
                ?: return@run null
            // Never cache direct-origin if VPN became active mid-flight (prevents VPN exit IP poisoning 6h cache).
            if (_uiState.value.vpn.state.isActive) return@run null
            runCatching {
                prefs.edit()
                    .putString(KEY_ORIGIN_JSON, json.encodeToString(GlobePoint.serializer(), fresh))
                    .putLong(KEY_ORIGIN_TS_MS, System.currentTimeMillis())
                    .apply()
            }
            fresh
        }
        if (point != null) {
            cachedGlobeOrigin = point
            if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                recomputeGlobeLocations()
            } else {
                _globeLocations.update { cur -> cur.copy(origin = point) }
            }
        } else {
            globeOriginFetched = false
        }
    }
}

private suspend fun fetchOriginFromEndpoints(originFallback: String): GlobePoint? =
    fetchOriginEndpoint(
        url = AppConstants.DEFAULT_GEOIP_LOOKUP_URL,
        countryKey = "country",
        requireSuccessFlag = true,
        originFallback = originFallback,
    ) ?: fetchOriginEndpoint(
        url = "https://ipapi.co/json/",
        countryKey = "country_name",
        requireSuccessFlag = false,
        originFallback = originFallback,
    )

private suspend fun fetchOriginEndpoint(
    url: String,
    countryKey: String,
    requireSuccessFlag: Boolean,
    originFallback: String,
): GlobePoint? = try {
    val initialUrl = url.toHttpUrlOrNull() ?: return null
    SafeHttpRedirects.execute(
        client = directOriginHttpClient,
        initialUrl = initialUrl,
        maxRedirects = 3,
        validateUrl = { target ->
            if (!target.scheme.equals("https", ignoreCase = true) ||
                !SafeImageLoader.isValidHttpsExternalUrl(target.toString())
            ) {
                throw SsrfBlockedException("Blocked origin endpoint: ${target.host}")
            }
        },
        buildRequest = { target -> Request.Builder().url(target).build() },
    ).use { resp ->
        if (!resp.isSuccessful) return@use null
        val body = resp.peekBody(MAX_ORIGIN_BODY_BYTES).string()
        val obj = com.qzyrium.vpn.core.JsonFormats.Default.decodeFromString<JsonObject>(body)
        if (requireSuccessFlag && obj["success"]?.jsonPrimitive?.booleanOrNull != true) {
            return@use null
        }
        val lat = obj["latitude"]?.jsonPrimitive?.doubleOrNull
        val lon = obj["longitude"]?.jsonPrimitive?.doubleOrNull
        if (lat == null || lon == null || lat !in -90.0..90.0 || lon !in -180.0..180.0) {
            return@use null
        }
        val city = obj["city"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
        val country = obj[countryKey]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
        val code = obj["country_code"]?.jsonPrimitive?.contentOrNull
            ?.trim()
            ?.uppercase(Locale.US)
            ?.takeIf { it.length == 2 }
        val label = when {
            city != null && country != null -> "$city, $country"
            country != null -> country
            code != null -> code
            else -> originFallback
        }
        GlobePoint(
            lat = lat.toFloat(),
            lon = lon.toFloat(),
            label = label,
            countryCode = code,
            city = city,
        )
    }
} catch (e: CancellationException) {
    throw e
} catch (_: Throwable) {
    null
}

internal object GlobePollPolicy {
    const val BASE_INTERVAL_MS: Long = 10_000L
    const val INITIAL_RESUME_STAGGER_MS: Long = 1_500L

    fun nextIntervalMs(consecutiveUnchangedPolls: Int): Long = when {
        consecutiveUnchangedPolls <= 0 -> BASE_INTERVAL_MS
        consecutiveUnchangedPolls == 1 -> 20_000L
        consecutiveUnchangedPolls == 2 -> 30_000L
        else -> 60_000L
    }
}

internal fun QzyriumViewModel.performSetDashboardGlobeVisible(visible: Boolean) {
    dashboardGlobeVisible = visible
    if (!visible) {
        globePollJob?.cancel()
        globePollJob = null
    } else if (
        appInForeground &&
        _uiState.value.activeDestination == NavDestination.DASHBOARD &&
        _uiState.value.vpn.state == VpnConnectionState.CONNECTED &&
        globePollJob?.isActive != true
    ) {
        startDashboardGlobePolling(staggerInitial = true)
    }
}

internal fun computeGlobeResolveSignature(
    activeProfileId: String?,
    mode: RoutingMode,
    origin: GlobePoint?,
    proxyGroups: List<ProxyGroup>,
    proxyNodes: Map<String, ProxyNodeInfo>,
    chains: List<List<String>>,
): Int {
    var sig = activeProfileId.hashCode()
    sig = sig * 31 + mode.ordinal
    sig = sig * 31 + (origin?.hashCode() ?: 0)
    for (g in proxyGroups) {
        sig = sig * 31 + g.name.hashCode()
        sig = sig * 31 + g.now.hashCode()
    }
    val uniqueChains = HashSet<List<String>>(chains.size)
    for (c in chains) {
        if (c.isNotEmpty()) uniqueChains.add(c)
    }
    sig = sig * 31 + uniqueChains.hashCode()
    var delayHash = 0
    for ((name, info) in proxyNodes) {
        val d = info.delay ?: 0
        if (d > 0) {
            delayHash = delayHash xor (name.hashCode() * 31 + d)
        }
    }
    sig = sig * 31 + delayHash
    return sig
}

internal fun QzyriumViewModel.startDashboardGlobePolling(staggerInitial: Boolean = true) {
    globePollJob?.cancel()
    if (!appInForeground || !dashboardGlobeVisible || _uiState.value.activeDestination != NavDestination.DASHBOARD) {
        globePollJob = null
        return
    }
    globePollJob = viewModelScope.launch {
        if (staggerInitial) {
            delay(GlobePollPolicy.INITIAL_RESUME_STAGGER_MS)
        }
        var lastPollSignature: Int? = null
        globeUnchangedPolls.set(0)
        while (
            isActive &&
            appInForeground &&
            dashboardGlobeVisible &&
            _uiState.value.activeDestination == NavDestination.DASHBOARD
        ) {
            if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                val chains = apiClient.getConnectionChains(apiClient.port, apiClient.secret)
                var st = _uiState.value
                val needsProxiesRefresh = st.proxyGroups.isEmpty() ||
                    _globeLocations.value.routes.any { (it.delay ?: 0) <= 0 }
                if (needsProxiesRefresh) {
                    val (freshGroups, freshNodes) = apiClient.getProxies()
                    if (isActive && freshGroups.isNotEmpty() && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                        var changed = false
                        _uiState.update { cur ->
                            val mergedNodes = cur.proxyNodes.toMutableMap()
                            for ((name, incoming) in freshNodes) {
                                val existing = mergedNodes[name]
                                val existingDelay = existing?.delay ?: 0
                                val incomingDelay = incoming.delay ?: 0
                                val merged = if (existingDelay > 0 && incomingDelay <= 0) {
                                    incoming.copy(delay = existingDelay)
                                } else {
                                    incoming
                                }
                                if (existing != merged) {
                                    changed = true
                                }
                                mergedNodes[name] = merged
                            }
                            if (cur.proxyGroups != freshGroups) {
                                changed = true
                            }
                            if (changed) {
                                val sel = cur.selectedGroupName?.takeIf { name -> freshGroups.any { it.name == name } }
                                    ?: freshGroups.firstOrNull()?.name
                                cur.copy(
                                    proxyGroups = freshGroups,
                                    proxyNodes = mergedNodes,
                                    selectedGroupName = sel,
                                )
                            } else {
                                cur
                            }
                        }
                        st = _uiState.value
                    }
                }
                val sig = computeGlobeResolveSignature(
                    activeProfileId = st.activeProfile?.id,
                    mode = st.settings.mode,
                    origin = cachedGlobeOrigin,
                    proxyGroups = st.proxyGroups,
                    proxyNodes = st.proxyNodes,
                    chains = chains,
                )
                val unchanged = if (lastPollSignature == sig) {
                    globeUnchangedPolls.incrementAndGet()
                } else {
                    lastPollSignature = sig
                    globeUnchangedPolls.set(0)
                    recomputeGlobeLocations(liveConnectionChains = chains)
                    globeResolveJob?.join()
                    0
                }
                // One-shot per VPN session latency probe for active exit nodes lacking recorded history.
                val missingExitNodes = _globeLocations.value.routes
                    .asSequence()
                    .filter { (it.delay ?: 0) <= 0 }
                    .map { it.name.substringAfterLast(" → ").trim() }
                    .filter { name ->
                        name.isNotEmpty() &&
                            (_uiState.value.proxyNodes[name]?.let { (it.delay ?: 0) <= 0 } == true)
                    }
                    .distinct()
                    .take(4)
                    .filter { autoProbedGlobeNodes.add(it) }
                    .toList()
                if (missingExitNodes.isNotEmpty() && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    val settings = _uiState.value.settings
                    val probed = coroutineScope {
                        missingExitNodes.map { exitName ->
                            async {
                                val ms = apiClient.testNodeDelay(
                                    node = exitName,
                                    testUrl = settings.delayTestUrl,
                                    timeoutMs = settings.delayTestTimeoutMs,
                                )
                                exitName to ms
                            }
                        }.awaitAll()
                    }
                    if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                        val positives = probed.mapNotNull { (name, ms) ->
                            if (ms != null && ms > 0) name to ms else null
                        }.toMap()
                        if (positives.isNotEmpty()) {
                            applyProxyDelayResults(positives)
                        }
                    }
                }
                delay(GlobePollPolicy.nextIntervalMs(unchanged))
            } else {
                delay(GlobePollPolicy.BASE_INTERVAL_MS)
            }
        }
    }
}

internal fun QzyriumViewModel.recomputeGlobeLocations(liveConnectionChains: List<List<String>>? = null) {
    globeResolveJob?.cancel()
    globeResolveJob = viewModelScope.launch(Dispatchers.IO) {
        val st = _uiState.value
        val connected = st.vpn.state == VpnConnectionState.CONNECTED
        if (!connected) {
            lastGlobeResolveSignature = 0
            val cleared = GlobeLocations(origin = cachedGlobeOrigin)
            if (_globeLocations.value != cleared) {
                _globeLocations.value = cleared
            }
            return@launch
        }
        val activeId = st.activeProfile?.id
        val chains = liveConnectionChains ?: _connectionsState.value.items.mapNotNull { c ->
            c.chains.takeIf { it.isNotEmpty() }
        }
        // Skip JSON serialization + JNI roundtrip when routing inputs and positive delays haven't changed.
        val sig = computeGlobeResolveSignature(
            activeProfileId = activeId,
            mode = st.settings.mode,
            origin = cachedGlobeOrigin,
            proxyGroups = st.proxyGroups,
            proxyNodes = st.proxyNodes,
            chains = chains,
        )
        if (sig == lastGlobeResolveSignature && _globeLocations.value.routes.isNotEmpty()) {
            return@launch
        }

        val yaml = if (activeId != null) {
            val cached = cachedProfileYaml
            if (cached != null && cached.first == activeId && cached.second.isNotEmpty()) {
                cached.second
            } else {
                val loaded = repository.readProfileYaml(activeId).orEmpty()
                cachedProfileYaml = activeId to loaded
                loaded
            }
        } else {
            ""
        }
        val resolved = NativeCore.safeResolveGlobeLocations(
            profileYaml = yaml,
            runDir = repository.runDir.absolutePath,
            groups = st.proxyGroups,
            nodes = st.proxyNodes,
            connectionChains = chains,
            origin = cachedGlobeOrigin,
            fallbackCountry = fallbackCountryCode(),
            mode = st.settings.mode,
            coreRunning = true,
        )
        lastGlobeResolveSignature = sig
        if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED && _globeLocations.value != resolved) {
            _globeLocations.value = resolved
        }
    }
}
