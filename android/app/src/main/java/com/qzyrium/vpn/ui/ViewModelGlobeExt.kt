package com.qzyrium.vpn.ui

import android.app.Application
import android.content.Context
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.VpnConnectionState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Request
import java.util.Locale
import java.util.TimeZone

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
    if (globeOriginFetched || _uiState.value.vpn.state == VpnConnectionState.CONNECTED) return
    globeOriginFetched = true
    viewModelScope.launch(Dispatchers.IO) {
        val prefs = getApplication<Application>()
            .getSharedPreferences(QzyriumViewModel.PREFS_CACHE_NAME, Context.MODE_PRIVATE)
        val cachedTs = prefs.getLong(KEY_ORIGIN_TS_MS, 0L)
        val cachedRaw = prefs.getString(KEY_ORIGIN_JSON, null)
        val cachedPoint = if (!cachedRaw.isNullOrBlank() && System.currentTimeMillis() - cachedTs < ORIGIN_CACHE_TTL_MS) {
            runCatching { json.decodeFromString<GlobePoint>(cachedRaw) }.getOrNull()
        } else {
            null
        }
        val point = cachedPoint ?: fetchOriginFromEndpoints()?.also { fresh ->
            runCatching {
                prefs.edit()
                    .putString(KEY_ORIGIN_JSON, json.encodeToString(GlobePoint.serializer(), fresh))
                    .putLong(KEY_ORIGIN_TS_MS, System.currentTimeMillis())
                    .apply()
            }
        }
        if (point != null) {
            cachedGlobeOrigin = point
            if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                recomputeGlobeLocations()
            } else {
                _uiState.update { cur ->
                    cur.copy(globeLocations = cur.globeLocations.copy(origin = point))
                }
            }
        } else {
            globeOriginFetched = false
        }
    }
}

private fun QzyriumViewModel.fetchOriginFromEndpoints(): GlobePoint? {
    runCatching {
        val req = Request.Builder().url("https://ipwho.is/").build()
        executeUpdateRequest(req).use { resp ->
            if (!resp.isSuccessful) return@use
            val body = resp.body?.string().orEmpty()
            val obj = json.decodeFromString<JsonObject>(body)
            if (obj["success"]?.jsonPrimitive?.booleanOrNull == true) {
                val lat = obj["latitude"]?.jsonPrimitive?.doubleOrNull
                val lon = obj["longitude"]?.jsonPrimitive?.doubleOrNull
                if (lat != null && lon != null && lat in -90.0..90.0 && lon in -180.0..180.0) {
                    val city = obj["city"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    val country = obj["country"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    val code = obj["country_code"]?.jsonPrimitive?.contentOrNull
                        ?.trim()
                        ?.uppercase(Locale.US)
                        ?.takeIf { it.length == 2 }
                    val label = when {
                        city != null && country != null -> "$city, $country"
                        country != null -> country
                        code != null -> code
                        else -> "Origin"
                    }
                    return GlobePoint(
                        lat = lat.toFloat(),
                        lon = lon.toFloat(),
                        label = label,
                        countryCode = code,
                        city = city,
                    )
                }
            }
        }
    }
    runCatching {
        val req = Request.Builder().url("https://ipapi.co/json/").build()
        executeUpdateRequest(req).use { resp ->
            if (!resp.isSuccessful) return@use
            val body = resp.body?.string().orEmpty()
            val obj = json.decodeFromString<JsonObject>(body)
            val lat = obj["latitude"]?.jsonPrimitive?.doubleOrNull
            val lon = obj["longitude"]?.jsonPrimitive?.doubleOrNull
            if (lat != null && lon != null && lat in -90.0..90.0 && lon in -180.0..180.0) {
                val city = obj["city"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                val country = obj["country_name"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                val code = obj["country_code"]?.jsonPrimitive?.contentOrNull
                    ?.trim()
                    ?.uppercase(Locale.US)
                    ?.takeIf { it.length == 2 }
                val label = when {
                    city != null && country != null -> "$city, $country"
                    country != null -> country
                    code != null -> code
                    else -> "Origin"
                }
                return GlobePoint(
                    lat = lat.toFloat(),
                    lon = lon.toFloat(),
                    label = label,
                    countryCode = code,
                    city = city,
                )
            }
        }
    }
    return null
}

internal fun QzyriumViewModel.startDashboardGlobePolling() {
    globePollJob?.cancel()
    globePollJob = viewModelScope.launch {
        while (isActive && appInForeground && _uiState.value.activeDestination == NavDestination.DASHBOARD) {
            if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                val (_, _, items) = apiClient.getConnections()
                recomputeGlobeLocations(liveConnections = items)
            }
            delay(10_000L)
        }
    }
}

internal fun QzyriumViewModel.recomputeGlobeLocations(liveConnections: List<ConnectionEntry>? = null) {
    globeResolveJob?.cancel()
    globeResolveJob = viewModelScope.launch(Dispatchers.IO) {
        val st = _uiState.value
        val connected = st.vpn.state == VpnConnectionState.CONNECTED
        if (!connected) {
            lastGlobeResolveSignature = 0
            val cleared = GlobeLocations(origin = cachedGlobeOrigin)
            if (st.globeLocations != cleared) {
                _uiState.update { it.copy(globeLocations = cleared) }
            }
            return@launch
        }
        val activeId = st.activeProfile?.id
        val conns = liveConnections ?: st.connections
        // Skip JSON serialization + JNI roundtrip when routing inputs haven't changed.
        var sig = activeId.hashCode()
        sig = sig * 31 + st.settings.mode.ordinal
        sig = sig * 31 + (cachedGlobeOrigin?.hashCode() ?: 0)
        for (g in st.proxyGroups) {
            sig = sig * 31 + g.name.hashCode()
            sig = sig * 31 + g.now.hashCode()
        }
        val uniqueChains = HashSet<List<String>>(conns.size)
        for (c in conns) {
            if (c.chains.isNotEmpty()) uniqueChains.add(c.chains)
        }
        sig = sig * 31 + uniqueChains.hashCode()
        if (sig == lastGlobeResolveSignature && st.globeLocations.routes.isNotEmpty()) {
            return@launch
        }

        val yaml = if (activeId != null) {
            if (cachedProfileYamlId == activeId && cachedProfileYamlText.isNotEmpty()) {
                cachedProfileYamlText
            } else {
                val loaded = repository.readProfileYaml(activeId).orEmpty()
                cachedProfileYamlId = activeId
                cachedProfileYamlText = loaded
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
            connections = conns,
            origin = cachedGlobeOrigin,
            fallbackCountry = fallbackCountryCode(),
            mode = st.settings.mode,
            coreRunning = true,
        )
        lastGlobeResolveSignature = sig
        if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED && _uiState.value.globeLocations != resolved) {
            _uiState.update { it.copy(globeLocations = resolved) }
        }
    }
}
