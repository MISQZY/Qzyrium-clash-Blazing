package com.qzyrium.vpn.ui

import android.app.Application
import android.content.ComponentCallbacks2
import android.content.Context
import android.os.Build
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.AppIconManager
import com.qzyrium.vpn.core.AppIconStyle
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.ProfileLogoCache
import com.qzyrium.vpn.core.ServiceCheckRunner
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.ServiceCheckResultItem
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import java.io.IOException
import java.util.Locale
import java.util.TimeZone
import java.util.UUID
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong

data class QzyriumUiState(
    val initialDataLoaded: Boolean = false,
    val activeDestination: NavDestination = NavDestination.DASHBOARD,
    val settings: AppSettings = AppSettings(),
    val customThemes: List<CustomThemePack> = emptyList(),
    val profiles: List<ProfileItem> = emptyList(),
    val activeProfileId: String? = null,
    val vpn: VpnServiceSnapshot = VpnServiceSnapshot(),
    val proxyGroups: List<ProxyGroup> = emptyList(),
    val proxyNodes: Map<String, ProxyNodeInfo> = emptyMap(),
    val selectedGroupName: String? = null,
    val testingGroups: Set<String> = emptySet(),
    val testingAllGroups: Boolean = false,
    val connections: List<ConnectionEntry> = emptyList(),
    val connectionsDownloadTotal: Long = 0L,
    val connectionsUploadTotal: Long = 0L,
    val globeLocations: GlobeLocations = GlobeLocations(),
    val serviceCheckOpen: Boolean = false,
    val serviceCheckRunning: Boolean = false,
    val serviceCheckIp: ExitIpInfo? = null,
    val serviceCheckResults: List<ServiceCheckResultItem> = emptyList(),
    val downloadingGeoTarget: String? = null,
    val liveRules: List<RuleEntry> = emptyList(),
    val logs: List<LogEntry> = emptyList(),
    val logsPaused: Boolean = false,
    val installedApps: List<InstalledAppItem> = emptyList(),
    val loadingInstalledApps: Boolean = false,
    val importingProfile: Boolean = false,
    val tvImportUrl: String? = null,
    val pendingDeepLinkUrl: String? = null,
    val pendingDeepLinkName: String? = null,
    val toastMessage: String? = null,
    val coreVersion: String = "",
    val mihomoVersion: String? = null,
    val checkingAppUpdate: Boolean = false,
    val downloadingAppUpdate: Boolean = false,
    val appUpdateDownloadProgress: Int? = null,
    val appUpdateVersion: String? = null,
    val appUpdateUrl: String? = null,
    val appUpdateSha256: String? = null,
    val appUpdateNotes: String? = null,
) {
    val downloadingGeo: Boolean get() = downloadingGeoTarget != null

    val activeProfile: ProfileItem?
        get() = profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()
}

class QzyriumViewModel(application: Application) : AndroidViewModel(application) {

    companion object {
        private const val GITHUB_RELEASES_URL = "https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"
        private val SHA256_HEX_REGEX = Regex("^[0-9a-f]{64}$")
        private const val PREFS_CACHE_NAME = "qzyrium_power_cache"
        private const val KEY_LAST_UPDATE_CHECK_MS = "last_update_check_ms"
        private const val KEY_CACHED_UPDATE_VER = "cached_update_version"
        private const val KEY_CACHED_UPDATE_URL = "cached_update_url"
        private const val KEY_CACHED_UPDATE_SHA = "cached_update_sha256"
        private const val KEY_CACHED_UPDATE_NOTES = "cached_update_notes"
        private const val KEY_ORIGIN_JSON = "cached_origin_json"
        private const val KEY_ORIGIN_TS_MS = "cached_origin_ts_ms"
        private const val SILENT_UPDATE_MIN_INTERVAL_MS = 6L * 60L * 60L * 1000L
        private const val ORIGIN_CACHE_TTL_MS = 6L * 60L * 60L * 1000L
        private val ALLOWED_UPDATE_HOSTS = setOf(
            "github.com",
            "objects.githubusercontent.com",
            "release-assets.githubusercontent.com",
        )
    }

    private val repository = AppRepository(application.applicationContext)
    private val apiClient = MihomoApiClient()
    private val json = Json { ignoreUnknownKeys = true }

    private val updateHttpClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(12, TimeUnit.SECONDS)
        .callTimeout(15, TimeUnit.SECONDS)
        .build()

    private val _uiState = MutableStateFlow(QzyriumUiState())
    val uiState: StateFlow<QzyriumUiState> = _uiState.asStateFlow()

    @Volatile
    private var appInForeground: Boolean = true

    private val tvServerMutex = Mutex()
    private val settingsPersistMutex = Mutex()
    private val rulesPersistMutex = Mutex()
    private val settingsVersion = AtomicLong(0L)
    private var lastPersistedSettingsVersion = 0L
    private val rulesSaveVersion = AtomicLong(0L)

    @Volatile
    private var tvServer: TvWebImportServer? = null
    private var connectionsPollJob: Job? = null
    private var globePollJob: Job? = null
    private var globeResolveJob: Job? = null
    private var logsCollectJob: Job? = null
    private var offlineProxiesJob: Job? = null
    private var loadingAppsJob: Job? = null
    private var serviceCheckJob: Job? = null
    @Volatile
    private var lastConnectedSessionKey: String? = null
    @Volatile
    private var cachedGlobeOrigin: GlobePoint? = null
    @Volatile
    private var globeOriginFetched: Boolean = false
    @Volatile
    private var cachedProfileYamlId: String? = null
    @Volatile
    private var cachedProfileYamlText: String = ""
    @Volatile
    private var lastGlobeResolveSignature: Int = 0
    @Volatile
    private var initialUpdateCheckSucceeded: Boolean = false

    init {
        loadInitialData()
        observeVpnService()
    }

    private fun activeVpnMixedPort(): Int? {
        val st = _uiState.value
        return if (st.vpn.state == VpnConnectionState.CONNECTED) st.settings.mixedPort else null
    }

    private fun executeUpdateRequest(req: Request): okhttp3.Response {
        val proxyPort = activeVpnMixedPort()
        if (proxyPort != null && proxyPort in 1024..65535) {
            val proxied = runCatching {
                updateHttpClient.newBuilder()
                    .proxy(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", proxyPort)))
                    .build()
                    .newCall(req)
                    .execute()
            }.getOrNull()
            if (proxied != null) return proxied
        }
        return updateHttpClient.newCall(req).execute()
    }

    private fun isRu(): Boolean = _uiState.value.settings.language.startsWith("ru", ignoreCase = true)
    private fun msg(ru: String, en: String): String = if (isRu()) ru else en

    private fun loadInitialData() {
        viewModelScope.launch(Dispatchers.IO) {
            try {
                val loadedSettings = repository.loadSettings()
                val actualIcon = AppIconManager.currentActiveIconId(getApplication())
                val settings = if (loadedSettings.appIcon != actualIcon) {
                    loadedSettings.copy(appIcon = actualIcon)
                } else {
                    loadedSettings
                }
                val customThemes = repository.loadCustomThemes()
                val (activeId, profiles) = repository.loadProfiles()
                val coreVer = NativeCore.safeCoreVersion()
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    apiClient.port = settings.controllerPort
                }
                _uiState.update { cur ->
                    val effectiveSettings = if (settingsVersion.get() > 0L) cur.settings else settings
                    cur.copy(
                        initialDataLoaded = true,
                        settings = effectiveSettings,
                        customThemes = customThemes,
                        profiles = profiles,
                        activeProfileId = activeId,
                        coreVersion = coreVer,
                    )
                }
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    refreshOfflineProxies()
                    fetchDirectOriginIfNeeded()
                } else if (appInForeground && _uiState.value.activeDestination == NavDestination.DASHBOARD) {
                    startDashboardGlobePolling()
                }
                checkAppUpdate(silent = true)
            } finally {
                if (!_uiState.value.initialDataLoaded) {
                    _uiState.update { it.copy(initialDataLoaded = true) }
                }
            }
        }
    }

    private fun observeVpnService() {
        viewModelScope.launch {
            VpnIpcClient.snapshot.collect { snap ->
                val secret = VpnIpcClient.controllerSecret
                if (secret.isNotBlank()) {
                    apiClient.secret = secret
                }
                val port = VpnIpcClient.controllerPort
                if (port in 1024..65535) {
                    apiClient.port = port
                }
                val wasConnected = _uiState.value.vpn.state == VpnConnectionState.CONNECTED
                val sessionKey = if (snap.state == VpnConnectionState.CONNECTED) {
                    "${snap.connectedSinceMs}:${secret}:${port}"
                } else {
                    null
                }
                val isNewConnectedSession = snap.state == VpnConnectionState.CONNECTED &&
                    (!wasConnected || sessionKey != lastConnectedSessionKey)
                _uiState.update { it.copy(vpn = snap) }
                if (isNewConnectedSession) {
                    lastConnectedSessionKey = sessionKey
                    ProfileLogoCache.clearFailed()
                    refreshLiveProxiesWithRetry()
                    refreshMihomoVersion()
                    if (!initialUpdateCheckSucceeded) {
                        viewModelScope.launch(Dispatchers.IO) {
                            delay(3000L)
                            if (!initialUpdateCheckSucceeded) {
                                checkAppUpdate(silent = true)
                            }
                        }
                    }
                    if (appInForeground && _uiState.value.activeDestination == NavDestination.RULES) {
                        refreshLiveRules()
                    }
                    if (appInForeground && _uiState.value.activeDestination == NavDestination.CONNECTIONS) {
                        startConnectionsPolling()
                    }
                    if (appInForeground && _uiState.value.activeDestination == NavDestination.DASHBOARD) {
                        startDashboardGlobePolling()
                    }
                } else if (snap.state != VpnConnectionState.CONNECTED && wasConnected) {
                    lastConnectedSessionKey = null
                    globePollJob?.cancel()
                    globePollJob = null
                    _uiState.update {
                        it.copy(
                            connections = emptyList(),
                            connectionsDownloadTotal = 0L,
                            connectionsUploadTotal = 0L,
                            liveRules = emptyList(),
                            globeLocations = GlobeLocations(origin = cachedGlobeOrigin),
                        )
                    }
                    refreshOfflineProxies()
                    fetchDirectOriginIfNeeded()
                }
            }
        }
    }

    private fun startLogsCollection() {
        VpnIpcClient.setLogsSubscribed(!_uiState.value.logsPaused)
        if (logsCollectJob?.isActive == true) return
        logsCollectJob = viewModelScope.launch {
            VpnIpcClient.logs.collect { list ->
                if (!_uiState.value.logsPaused) {
                    _uiState.update { it.copy(logs = list) }
                }
            }
        }
    }

    private fun stopLogsCollection() {
        logsCollectJob?.cancel()
        logsCollectJob = null
        VpnIpcClient.setLogsSubscribed(false)
    }

    fun onAppForegroundChanged(inForeground: Boolean) {
        appInForeground = inForeground
        if (inForeground) {
            VpnIpcClient.bind(getApplication())
            val dest = _uiState.value.activeDestination
            if (dest == NavDestination.CONNECTIONS) {
                startConnectionsPolling()
            } else if (dest == NavDestination.DASHBOARD && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                startDashboardGlobePolling()
            } else if (dest == NavDestination.LOGS) {
                startLogsCollection()
            } else if (dest == NavDestination.RULES && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                refreshLiveRules()
            }
        } else {
            stopTvWebImport()
            connectionsPollJob?.cancel()
            connectionsPollJob = null
            globePollJob?.cancel()
            globePollJob = null
            stopLogsCollection()
            VpnIpcClient.unbind(getApplication())
            // Release transient UI lists and idle HTTP sockets while backgrounded to minimize RAM.
            // Preserve paused logs so resuming doesn't permanently wipe the user's paused log view.
            _uiState.update {
                it.copy(
                    connections = emptyList(),
                    logs = if (it.logsPaused) it.logs else emptyList(),
                    liveRules = emptyList(),
                )
            }
            viewModelScope.launch(Dispatchers.IO) {
                runCatching { NetworkClients.sharedHttpClient.connectionPool.evictAll() }
            }
        }
    }

    fun onTrimMemory(level: Int) {
        if (level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) {
            _uiState.update {
                it.copy(
                    installedApps = emptyList(),
                    connections = if (it.activeDestination != NavDestination.CONNECTIONS) emptyList() else it.connections,
                    liveRules = if (it.activeDestination != NavDestination.RULES) emptyList() else it.liveRules,
                    logs = if (it.activeDestination != NavDestination.LOGS) emptyList() else it.logs,
                )
            }
            viewModelScope.launch(Dispatchers.IO) {
                runCatching { NetworkClients.sharedHttpClient.connectionPool.evictAll() }
            }
        }
    }

    fun selectDestination(dest: NavDestination) {
        _uiState.update { it.copy(activeDestination = dest) }
        if (dest == NavDestination.CONNECTIONS && appInForeground) {
            startConnectionsPolling()
        } else {
            connectionsPollJob?.cancel()
            connectionsPollJob = null
        }
        if (dest == NavDestination.DASHBOARD && appInForeground && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            startDashboardGlobePolling()
        } else {
            globePollJob?.cancel()
            globePollJob = null
        }
        if (dest == NavDestination.LOGS && appInForeground) {
            startLogsCollection()
        } else {
            stopLogsCollection()
            if (_uiState.value.logs.isNotEmpty()) {
                _uiState.update { it.copy(logs = emptyList()) }
            }
        }
        when (dest) {
            NavDestination.PROXIES -> {
                if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    refreshLiveProxies()
                } else {
                    refreshOfflineProxies()
                }
            }
            NavDestination.RULES -> {
                if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    refreshLiveRules()
                }
            }
            else -> Unit
        }
    }

    private fun startConnectionsPolling() {
        connectionsPollJob?.cancel()
        connectionsPollJob = viewModelScope.launch {
            while (isActive && appInForeground) {
                if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    val (dl, ul, items) = apiClient.getConnections()
                    _uiState.update {
                        it.copy(
                            connections = items,
                            connectionsDownloadTotal = dl,
                            connectionsUploadTotal = ul,
                        )
                    }
                }
                delay(2000L)
            }
        }
    }

    fun refreshConnections() {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return
        viewModelScope.launch {
            val (dl, ul, items) = apiClient.getConnections()
            _uiState.update {
                it.copy(
                    connections = items,
                    connectionsDownloadTotal = dl,
                    connectionsUploadTotal = ul,
                )
            }
        }
    }

    fun closeConnection(id: String) {
        viewModelScope.launch {
            apiClient.closeConnection(id)
            refreshConnections()
        }
    }

    fun closeAllConnections() {
        viewModelScope.launch {
            apiClient.closeAllConnections()
            refreshConnections()
        }
    }

    fun openAndRunServiceCheck() {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
            showToast(msg("Сначала подключите VPN для проверки сервисов", "Connect VPN first to run Service Check"))
            return
        }
        if (_uiState.value.serviceCheckRunning) return
        _uiState.update {
            it.copy(
                serviceCheckOpen = true,
                serviceCheckRunning = true,
                serviceCheckIp = null,
                serviceCheckResults = emptyList(),
            )
        }
        val port = _uiState.value.settings.mixedPort
        serviceCheckJob?.cancel()
        serviceCheckJob = viewModelScope.launch {
            try {
                val (ip, results) = ServiceCheckRunner.runChecks(port)
                if (isActive && _uiState.value.serviceCheckOpen) {
                    _uiState.update {
                        it.copy(
                            serviceCheckIp = ip,
                            serviceCheckResults = results,
                        )
                    }
                }
            } finally {
                _uiState.update { it.copy(serviceCheckRunning = false) }
            }
        }
    }

    fun closeServiceCheck() {
        serviceCheckJob?.cancel()
        serviceCheckJob = null
        _uiState.update { it.copy(serviceCheckOpen = false, serviceCheckRunning = false) }
    }

    fun clearToast(expected: String? = null) {
        _uiState.update { cur ->
            if (expected == null || cur.toastMessage == expected) cur.copy(toastMessage = null) else cur
        }
    }

    fun showToast(message: String) {
        val localized = NativeCore.localizeCoreError(message, isRu())
        _uiState.update { it.copy(toastMessage = localized) }
    }

    fun setRoutingMode(mode: RoutingMode) {
        updateSettings { it.copy(mode = mode) }
        if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            VpnIpcClient.notifyModeChanged(mode)
            viewModelScope.launch {
                apiClient.setMode(mode)
                recomputeGlobeLocations()
            }
        }
    }

    fun selectProfile(profileId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val (activeId, profiles) = repository.setActiveProfile(profileId)
            cachedProfileYamlId = null
            cachedProfileYamlText = ""
            lastGlobeResolveSignature = 0
            _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
            val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                _uiState.value.vpn.state == VpnConnectionState.CONNECTING
            if (activeVpn) {
                QzyriumVpnService.reloadVpn(getApplication())
            } else {
                refreshOfflineProxies()
            }
        }
    }

    fun deleteProfile(profileId: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val wasActive = _uiState.value.activeProfile?.id == profileId
            val (activeId, profiles) = repository.deleteProfile(profileId)
            _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
            val connected = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                _uiState.value.vpn.state == VpnConnectionState.CONNECTING
            if (connected && wasActive) {
                if (activeId == null) {
                    QzyriumVpnService.stopVpn(getApplication())
                } else {
                    QzyriumVpnService.reloadVpn(getApplication())
                }
            } else if (!connected) {
                refreshOfflineProxies()
            }
        }
    }

    suspend fun readProfileYamlAsync(profileId: String): String = withContext(Dispatchers.IO) {
        repository.readProfileYaml(profileId).orEmpty()
    }

    suspend fun saveProfileYamlChecked(profileId: String, yaml: String): String? = withContext(Dispatchers.IO) {
        val cleaned = yaml.trim()
        if (cleaned.isEmpty()) {
            return@withContext msg("YAML профиля пуст", "Profile YAML cannot be empty")
        }
        val settings = _uiState.value.settings
        val customRules = _uiState.value.profiles
            .firstOrNull { it.id == profileId }
            ?.customRules
            .orEmpty()
        if (NativeCore.isLoaded) {
            val rulesJson = runCatching { json.encodeToString(customRules) }.getOrDefault("[]")
            val validationError = runCatching {
                NativeCore.safeBuildConfig(
                    profileYaml = yaml,
                    mixedPort = settings.mixedPort,
                    controllerPort = settings.controllerPort,
                    settingsJson = "",
                    customRulesJson = rulesJson,
                )
            }.exceptionOrNull()
            if (validationError != null) {
                val rawErr = validationError.message
                    ?.takeIf { it.isNotBlank() }
                    ?: msg("Некорректный YAML профиля", "Invalid profile YAML")
                val localized = NativeCore.localizeCoreError(rawErr, isRu())
                showToast(localized)
                return@withContext localized
            }
        }
        val saved = repository.saveProfileYaml(profileId, yaml)
        if (saved.isSuccess) {
            cachedProfileYamlId = null
            val (activeId, profiles) = repository.loadProfiles()
            _uiState.update {
                it.copy(
                    activeProfileId = activeId,
                    profiles = profiles,
                    toastMessage = msg("YAML профиля сохранён", "Profile YAML saved"),
                )
            }
            val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                _uiState.value.vpn.state == VpnConnectionState.CONNECTING
            if (activeId == profileId && activeVpn) {
                QzyriumVpnService.reloadVpn(getApplication())
            } else if (!activeVpn) {
                refreshOfflineProxies()
            }
            null
        } else {
            val rawErr = saved.exceptionOrNull()?.message
                ?: msg("Не удалось сохранить YAML", "Failed to save YAML")
            val localized = NativeCore.localizeCoreError(rawErr, isRu())
            showToast(localized)
            localized
        }
    }

    fun saveProfileYaml(profileId: String, yaml: String) {
        viewModelScope.launch {
            saveProfileYamlChecked(profileId, yaml)
        }
    }

    fun importSubscription(url: String, name: String?, sendHwid: Boolean = false) {
        viewModelScope.launch {
            _uiState.update { it.copy(importingProfile = true) }
            try {
                val result = repository.importRemoteSubscription(
                    url = url,
                    customName = name,
                    sendHwid = sendHwid,
                    proxyPort = activeVpnMixedPort(),
                )
                result.onSuccess { item ->
                    cachedProfileYamlId = null
                    val (activeId, profiles) = withContext(Dispatchers.IO) { repository.loadProfiles() }
                    _uiState.update {
                        it.copy(
                            activeProfileId = activeId,
                            profiles = profiles,
                            pendingDeepLinkUrl = null,
                            pendingDeepLinkName = null,
                            toastMessage = msg("Импортировано: ${item.name}", "Imported: ${item.name}"),
                        )
                    }
                    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                        refreshOfflineProxies()
                    }
                }.onFailure { err ->
                    showToast(err.message ?: msg("Ошибка импорта", "Import failed"))
                }
            } finally {
                _uiState.update { it.copy(importingProfile = false) }
            }
        }
    }

    fun importLocalYaml(name: String, yaml: String) {
        viewModelScope.launch {
            _uiState.update { it.copy(importingProfile = true) }
            try {
                val result = repository.importLocalYaml(name, yaml)
                result.onSuccess { item ->
                    cachedProfileYamlId = null
                    val (activeId, profiles) = withContext(Dispatchers.IO) { repository.loadProfiles() }
                    _uiState.update {
                        it.copy(
                            activeProfileId = activeId,
                            profiles = profiles,
                            pendingDeepLinkUrl = null,
                            pendingDeepLinkName = null,
                            toastMessage = msg("Добавлено: ${item.name}", "Added: ${item.name}"),
                        )
                    }
                    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                        refreshOfflineProxies()
                    }
                }.onFailure { err ->
                    showToast(err.message ?: msg("Некорректная конфигурация", "Invalid configuration"))
                }
            } finally {
                _uiState.update { it.copy(importingProfile = false) }
            }
        }
    }

    fun refreshProfile(profile: ProfileItem) {
        val url = profile.url ?: return
        viewModelScope.launch {
            _uiState.update { it.copy(importingProfile = true) }
            try {
                val result = repository.importRemoteSubscription(
                    url = url,
                    customName = profile.name,
                    sendHwid = profile.sendHwid,
                    existingId = profile.id,
                    proxyPort = activeVpnMixedPort(),
                )
                result.onSuccess { item ->
                    cachedProfileYamlId = null
                    cachedProfileYamlText = ""
                    lastGlobeResolveSignature = 0
                    val (activeId, profiles) = withContext(Dispatchers.IO) { repository.loadProfiles() }
                    _uiState.update {
                        it.copy(
                            activeProfileId = activeId,
                            profiles = profiles,
                            toastMessage = msg("Обновлено: ${item.name}", "Updated: ${item.name}"),
                        )
                    }
                    val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                        _uiState.value.vpn.state == VpnConnectionState.CONNECTING
                    if (activeId == item.id && activeVpn) {
                        QzyriumVpnService.reloadVpn(getApplication())
                    } else if (!activeVpn) {
                        refreshOfflineProxies()
                    }
                }.onFailure { err ->
                    showToast(err.message ?: msg("Ошибка обновления", "Update failed"))
                }
            } finally {
                _uiState.update { it.copy(importingProfile = false) }
            }
        }
    }

    fun handleDeepLink(rawUri: String) {
        viewModelScope.launch(Dispatchers.IO) {
            val parsed = NativeCore.safeParseDeepLink(rawUri) ?: return@launch
            withContext(Dispatchers.Main) {
                selectDestination(NavDestination.PROFILES)
                _uiState.update {
                    it.copy(
                        pendingDeepLinkUrl = parsed.first,
                        pendingDeepLinkName = parsed.second,
                    )
                }
            }
        }
    }

    fun dismissPendingDeepLink() {
        _uiState.update { it.copy(pendingDeepLinkUrl = null, pendingDeepLinkName = null) }
    }

    fun selectProxyGroup(groupName: String) {
        _uiState.update { it.copy(selectedGroupName = groupName) }
    }

    fun selectProxyNode(groupName: String, nodeName: String) {
        val group = _uiState.value.proxyGroups.firstOrNull { it.name == groupName }
        if (group != null && !group.type.equals("Selector", ignoreCase = true)) {
            showToast(
                msg(
                    "Группа «$groupName» (${group.type}) выбирает узел автоматически",
                    "Group \"$groupName\" (${group.type}) selects nodes automatically",
                ),
            )
            return
        }
        val previousNow = group?.now
        updateSettings { cur ->
            val trimmed = if (cur.selectedGroupProxies.size > 64) {
                cur.selectedGroupProxies.entries.toList().takeLast(63).associate { it.key to it.value }
            } else {
                cur.selectedGroupProxies
            }
            cur.copy(selectedGroupProxies = trimmed + (groupName to nodeName))
        }
        _uiState.update { st ->
            st.copy(
                proxyGroups = st.proxyGroups.map { g ->
                    if (g.name == groupName) g.copy(now = nodeName) else g
                },
            )
        }
        if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            recomputeGlobeLocations()
            viewModelScope.launch {
                val ok = apiClient.selectProxy(groupName, nodeName)
                if (ok) {
                    apiClient.closeAllConnections()
                    recomputeGlobeLocations()
                } else {
                    if (previousNow != null) {
                        updateSettings { cur ->
                            cur.copy(selectedGroupProxies = cur.selectedGroupProxies + (groupName to previousNow))
                        }
                    }
                    refreshLiveProxies()
                    showToast(
                        msg(
                            "Не удалось переключить узел в «$groupName»",
                            "Failed to switch node in \"$groupName\"",
                        ),
                    )
                }
            }
        }
    }

    fun testGroupDelays(groupName: String) {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
            showToast(msg("Подключите VPN для замера задержки", "Connect VPN to run latency tests"))
            return
        }
        if (groupName in _uiState.value.testingGroups) return
        viewModelScope.launch {
            _uiState.update { it.copy(testingGroups = it.testingGroups + groupName) }
            try {
                val st = _uiState.value.settings
                val results = apiClient.testGroupDelay(groupName, st.delayTestUrl, st.delayTestTimeoutMs)
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
                _uiState.update { cur ->
                    val updatedNodes = cur.proxyNodes.toMutableMap()
                    for ((nodeName, delay) in results) {
                        val existing = updatedNodes[nodeName] ?: ProxyNodeInfo(name = nodeName)
                        updatedNodes[nodeName] = existing.copy(delay = delay)
                    }
                    cur.copy(proxyNodes = updatedNodes)
                }
            } finally {
                _uiState.update { cur -> cur.copy(testingGroups = cur.testingGroups - groupName) }
            }
        }
    }

    fun testAllGroupsDelays() {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
            showToast(msg("Подключите VPN для замера задержки", "Connect VPN to run latency tests"))
            return
        }
        if (_uiState.value.testingAllGroups) return
        val mode = _uiState.value.settings.mode
        val alreadyTesting = _uiState.value.testingGroups
        val visibleGroups = _uiState.value.proxyGroups.filter { g ->
            !g.hidden &&
                g.name !in alreadyTesting &&
                g.name != "DIRECT" &&
                g.name != "REJECT" &&
                (mode == RoutingMode.GLOBAL || g.name != "GLOBAL")
        }
        if (visibleGroups.isEmpty()) return

        viewModelScope.launch {
            val allNames = visibleGroups.map { it.name }.toSet()
            _uiState.update {
                it.copy(
                    testingAllGroups = true,
                    testingGroups = it.testingGroups + allNames,
                )
            }
            try {
                val st = _uiState.value.settings
                val gate = Semaphore(3)
                coroutineScope {
                    visibleGroups.map { group ->
                        async {
                            gate.withPermit {
                                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                                val results = apiClient.testGroupDelay(group.name, st.delayTestUrl, st.delayTestTimeoutMs)
                                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                                _uiState.update { cur ->
                                    val updatedNodes = cur.proxyNodes.toMutableMap()
                                    for ((nodeName, delay) in results) {
                                        val existing = updatedNodes[nodeName] ?: ProxyNodeInfo(name = nodeName)
                                        updatedNodes[nodeName] = existing.copy(delay = delay)
                                    }
                                    cur.copy(
                                        proxyNodes = updatedNodes,
                                        testingGroups = cur.testingGroups - group.name,
                                    )
                                }
                            }
                        }
                    }.awaitAll()
                }
            } finally {
                _uiState.update { cur ->
                    cur.copy(
                        testingAllGroups = false,
                        testingGroups = cur.testingGroups - allNames,
                    )
                }
            }
        }
    }

    private fun mutateActiveProfileRules(transform: (List<CustomRuleItem>) -> List<CustomRuleItem>): Boolean {
        var targetProfileId: String? = null
        var updatedRules: List<CustomRuleItem>? = null
        _uiState.update { cur ->
            val profile = cur.activeProfile ?: return@update cur
            val next = transform(profile.customRules)
            targetProfileId = profile.id
            updatedRules = next
            cur.copy(
                profiles = cur.profiles.map { p ->
                    if (p.id == profile.id) p.copy(customRules = next) else p
                },
            )
        }
        val pid = targetProfileId ?: return false
        val rules = updatedRules ?: return false
        saveRulesAsync(pid, rules)
        return true
    }

    fun toggleRulePreset(presetId: String, specs: List<Triple<String, String, String>>) {
        val ok = mutateActiveProfileRules { current ->
            val prefix = "preset:$presetId:"
            val currentlyActive = current.any { it.id.startsWith(prefix) && it.enabled }
            val withoutPreset = current.filterNot { it.id.startsWith(prefix) }
            if (currentlyActive) {
                withoutPreset
            } else {
                val newItems = specs.mapIndexed { idx, (type, payload, target) ->
                    CustomRuleItem(
                        id = "$prefix$idx",
                        type = type,
                        payload = payload,
                        proxy = target,
                        position = "top",
                        enabled = true,
                    )
                }
                newItems + withoutPreset
            }
        }
        if (!ok) {
            showToast(msg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
        }
    }

    fun addCustomRule(action: String, ruleType: String, payload: String, target: String): Boolean {
        if (_uiState.value.activeProfile == null) {
            showToast(msg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
            return false
        }
        val (valid, err) = NativeCore.safeValidateRule(ruleType, payload)
        if (!valid) {
            showToast(err ?: msg("Некорректное правило", "Invalid rule"))
            return false
        }
        val item = CustomRuleItem(
            id = UUID.randomUUID().toString(),
            type = ruleType,
            payload = if (ruleType.equals("MATCH", ignoreCase = true)) "" else payload.trim(),
            proxy = target,
            position = if (action == "append") "bottom" else "top",
            enabled = true,
        )
        return mutateActiveProfileRules { it + item }
    }

    fun toggleCustomRule(ruleId: String) {
        mutateActiveProfileRules { current ->
            current.map { if (it.id == ruleId) it.copy(enabled = !it.enabled) else it }
        }
    }

    fun removeCustomRule(ruleId: String) {
        mutateActiveProfileRules { current ->
            current.filterNot { it.id == ruleId }
        }
    }

    private fun saveRulesAsync(profileId: String, updated: List<CustomRuleItem>) {
        val version = rulesSaveVersion.incrementAndGet()
        viewModelScope.launch(Dispatchers.IO) {
            rulesPersistMutex.withLock {
                if (version != rulesSaveVersion.get()) return@withLock
                val latestRules = _uiState.value.profiles
                    .firstOrNull { it.id == profileId }
                    ?.customRules
                    ?: updated
                val (activeId, profiles) = repository.saveCustomRules(profileId, latestRules)
                if (version == rulesSaveVersion.get()) {
                    _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
                    val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                        _uiState.value.vpn.state == VpnConnectionState.CONNECTING
                    if (activeVpn) {
                        QzyriumVpnService.reloadVpn(getApplication())
                    }
                }
            }
        }
    }

    fun toggleLogsPaused() {
        val nextPaused = !_uiState.value.logsPaused
        if (_uiState.value.activeDestination == NavDestination.LOGS && appInForeground) {
            VpnIpcClient.setLogsSubscribed(!nextPaused)
        }
        _uiState.update { cur ->
            val live = VpnIpcClient.logs.value
            cur.copy(
                logsPaused = nextPaused,
                logs = if (nextPaused || live.isEmpty()) cur.logs else live,
            )
        }
    }

    fun clearLogs() {
        VpnIpcClient.clearLogs()
        _uiState.update { it.copy(logs = emptyList()) }
    }

    fun setLanguage(lang: String) = updateSettings { it.copy(language = lang) }

    fun setTheme(pref: ThemePreference) = updateSettings {
        val id = when (pref) {
            ThemePreference.DARK -> "dark"
            ThemePreference.LIGHT -> "light"
            ThemePreference.SYSTEM -> "system"
        }
        it.copy(theme = pref, activeThemeId = id)
    }

    fun selectThemeId(themeId: String) {
        val customPack = _uiState.value.customThemes.firstOrNull { it.id == themeId }
        updateSettings {
            val pref = when {
                themeId.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
                themeId.equals("system", ignoreCase = true) -> ThemePreference.SYSTEM
                customPack?.mode.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
                else -> ThemePreference.DARK
            }
            it.copy(theme = pref, activeThemeId = themeId)
        }
    }

    fun selectAppIcon(iconId: String) {
        val style = AppIconStyle.fromId(iconId)
        if (_uiState.value.settings.appIcon.equals(style.id, ignoreCase = true)) return
        val ok = AppIconManager.applyIcon(getApplication(), style.id)
        if (ok) {
            updateSettings { it.copy(appIcon = style.id) }
            showToast(
                msg(
                    "Иконка изменена на «${style.labelRu}». Лаунчер обновит её через пару секунд.",
                    "Icon changed to \"${style.labelEn}\". Your launcher will refresh shortly.",
                ),
            )
        } else {
            showToast(msg("Не удалось сменить иконку приложения", "Failed to change app icon"))
        }
    }

    fun importCustomThemeJson(rawJson: String) {
        viewModelScope.launch(Dispatchers.IO) {
            repository.importCustomThemeJson(rawJson).onSuccess { pack ->
                val all = repository.loadCustomThemes()
                _uiState.update { it.copy(customThemes = all) }
                selectThemeId(pack.id)
                showToast(msg("Тема импортирована: ${pack.name}", "Theme imported: ${pack.name}"))
            }.onFailure { err ->
                showToast(err.message ?: msg("Некорректный JSON темы", "Invalid theme JSON"))
            }
        }
    }

    fun deleteCustomTheme(id: String) {
        viewModelScope.launch(Dispatchers.IO) {
            repository.deleteCustomTheme(id)
            val all = repository.loadCustomThemes()
            val resetActive = _uiState.value.settings.activeThemeId == id
            _uiState.update { it.copy(customThemes = all) }
            if (resetActive) {
                selectThemeId("dark")
            }
            showToast(msg("Тема удалена", "Theme deleted"))
        }
    }

    fun sampleThemeTemplateJson(): String = repository.sampleThemeTemplateJson()
    fun setEnableTun(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(enableTun = enabled) }
    fun setIpv6(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(ipv6 = enabled) }
    fun setAllowLan(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(allowLan = enabled) }
    fun setAutoConnectOnBoot(enabled: Boolean) = updateSettings { it.copy(autoConnectOnBoot = enabled) }
    fun setTvOverscan(enabled: Boolean) = updateSettings { it.copy(tvOverscanPadding = enabled) }
    fun setSplitTunnelMode(mode: SplitTunnelMode) = updateSettings(reloadVpn = true) { it.copy(splitTunnelMode = mode) }
    fun setDnsOverride(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(dnsOverrideEnabled = enabled) }
    fun setDnsFakeIp(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(dnsFakeIp = enabled) }
    fun setSnifferOverride(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(snifferOverrideEnabled = enabled) }
    fun setSnifferEnabled(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(snifferEnabled = enabled) }
    fun setDashboardSheetCollapsed(collapsed: Boolean) = updateSettings { it.copy(dashboardSheetCollapsed = collapsed) }

    fun updateNetworkPorts(mixedPort: Int, controllerPort: Int, delayUrl: String, userAgent: String): Boolean {
        if (mixedPort !in 1024..65535 || controllerPort !in 1024..65535) {
            showToast(msg("Порты должны быть в диапазоне 1024–65535", "Ports must be between 1024 and 65535"))
            return false
        }
        if (mixedPort == controllerPort) {
            showToast(msg("Mixed и Controller порты не должны совпадать", "Mixed and Controller ports must differ"))
            return false
        }
        val trimmedDelayUrl = delayUrl.trim()
        if (trimmedDelayUrl.isNotEmpty()) {
            val parsed = trimmedDelayUrl.toHttpUrlOrNull()
            if (parsed == null || (parsed.scheme != "http" && parsed.scheme != "https")) {
                showToast(
                    msg(
                        "URL теста задержки должен начинаться с http:// или https://",
                        "Delay test URL must be a valid http:// or https:// URL",
                    ),
                )
                return false
            }
        }
        val trimmedUa = userAgent.trim()
        if (trimmedUa.isNotEmpty()) {
            val validAscii = trimmedUa.length <= 256 && trimmedUa.all { ch -> ch.code in 0x20..0x7E }
            if (!validAscii) {
                showToast(
                    msg(
                        "User-Agent должен содержать только печатные ASCII-символы без переносов строк",
                        "User-Agent must contain only printable US-ASCII characters without line breaks",
                    ),
                )
                return false
            }
        }
        updateSettings(reloadVpn = true) {
            it.copy(
                mixedPort = mixedPort,
                controllerPort = controllerPort,
                delayTestUrl = trimmedDelayUrl.ifBlank { it.delayTestUrl },
                userAgent = trimmedUa.ifBlank { it.userAgent },
            )
        }
        showToast(msg("Сетевые настройки сохранены", "Network settings saved"))
        return true
    }

    suspend fun exportBackupJsonAsync(): String = withContext(Dispatchers.IO) {
        repository.exportBackupJson()
    }

    fun importBackupJson(raw: String) {
        viewModelScope.launch(Dispatchers.IO) {
            settingsPersistMutex.withLock {
                repository.importBackupJson(raw).onSuccess { count ->
                    val loadedSettings = repository.loadSettings()
                    val actualIcon = AppIconManager.currentActiveIconId(getApplication())
                    val customThemes = repository.loadCustomThemes()
                    val themeExists = loadedSettings.activeThemeId.lowercase() in setOf("dark", "light", "system") ||
                        customThemes.any { it.id == loadedSettings.activeThemeId }
                    val settings = loadedSettings.copy(
                        appIcon = actualIcon,
                        activeThemeId = if (themeExists) loadedSettings.activeThemeId else "dark",
                    )
                    if (settings != loadedSettings) {
                        repository.saveSettings(settings)
                    }
                    val ver = settingsVersion.incrementAndGet()
                    lastPersistedSettingsVersion = ver
                    cachedProfileYamlId = null
                    cachedProfileYamlText = ""
                    lastGlobeResolveSignature = 0
                    val (activeId, profiles) = repository.loadProfiles()
                    val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                        _uiState.value.vpn.state == VpnConnectionState.CONNECTING
                    if (!activeVpn) {
                        apiClient.port = settings.controllerPort
                    }
                    val restoredRu = settings.language.startsWith("ru", ignoreCase = true)
                    val restoredMsg = if (restoredRu) {
                        "Резервная копия восстановлена ($count)"
                    } else {
                        "Restored backup ($count profiles)"
                    }
                    _uiState.update {
                        it.copy(
                            settings = settings,
                            customThemes = customThemes,
                            profiles = profiles,
                            activeProfileId = activeId,
                            toastMessage = restoredMsg,
                        )
                    }
                    if (activeVpn) {
                        if (activeId == null) {
                            QzyriumVpnService.stopVpn(getApplication())
                        } else {
                            QzyriumVpnService.reloadVpn(getApplication())
                        }
                    } else {
                        refreshOfflineProxies()
                    }
                }.onFailure { err ->
                    showToast(err.message ?: msg("Ошибка восстановления бэкапа", "Backup restore failed"))
                }
            }
        }
    }

    fun downloadGeodata(target: String) {
        if (_uiState.value.downloadingGeo) return
        viewModelScope.launch {
            _uiState.update { it.copy(downloadingGeoTarget = target) }
            try {
                repository.downloadGeodataFile(target, proxyPort = activeVpnMixedPort()).onSuccess { bytes ->
                    showToast(msg("Обновлено $target (${bytes / 1024} КБ)", "Updated $target (${bytes / 1024} KB)"))
                }.onFailure { err ->
                    showToast(err.message ?: msg("Ошибка загрузки", "Download failed"))
                }
            } finally {
                _uiState.update { it.copy(downloadingGeoTarget = null) }
            }
        }
    }

    fun toggleSplitTunnelPackage(pkg: String) {
        updateSettings(reloadVpn = true) { cur ->
            val next = if (pkg in cur.splitTunnelPackages) {
                cur.splitTunnelPackages - pkg
            } else {
                cur.splitTunnelPackages + pkg
            }
            cur.copy(splitTunnelPackages = next)
        }
    }

    fun loadInstalledApps() {
        if (loadingAppsJob?.isActive == true) return
        loadingAppsJob = viewModelScope.launch {
            _uiState.update { it.copy(loadingInstalledApps = true) }
            try {
                val apps = repository.loadInstalledApps()
                _uiState.update { it.copy(installedApps = apps) }
            } finally {
                _uiState.update { it.copy(loadingInstalledApps = false) }
            }
        }
    }

    fun startTvWebImport() {
        viewModelScope.launch(Dispatchers.IO) {
            tvServerMutex.withLock {
                if (!appInForeground) return@withLock
                if (tvServer != null && _uiState.value.tvImportUrl != null) return@withLock
                tvServer?.stop()
                tvServer = null
                val server = TvWebImportServer(
                    onImportUrl = { url, name ->
                        val trimmed = url.trim()
                        if (trimmed.startsWith("http://", ignoreCase = true) || trimmed.startsWith("https://", ignoreCase = true)) {
                            importSubscription(trimmed, name, sendHwid = false)
                        } else {
                            // Support pasting vless://, ss://, trojan://, vmess:// share links in URL box
                            importLocalYaml(name?.ifBlank { "TV Import" } ?: "TV Import", trimmed)
                        }
                    },
                    onImportYaml = { name, yaml ->
                        importLocalYaml(name, yaml)
                    },
                )
                val url = server.start()
                if (url != null) {
                    tvServer = server
                    _uiState.update { it.copy(tvImportUrl = url) }
                } else {
                    server.stop()
                    _uiState.update { it.copy(tvImportUrl = null) }
                }
            }
        }
    }

    fun stopTvWebImport() {
        _uiState.update { it.copy(tvImportUrl = null) }
        viewModelScope.launch(Dispatchers.IO) {
            tvServerMutex.withLock {
                val srv = tvServer
                tvServer = null
                srv?.stop()
            }
        }
    }

    private fun refreshMihomoVersion() {
        viewModelScope.launch {
            val ver = apiClient.getVersion()
            if (!ver.isNullOrBlank()) {
                _uiState.update { it.copy(mihomoVersion = ver) }
            }
        }
    }

    private data class AndroidReleaseInfo(
        val version: String,
        val downloadUrl: String?,
        val sha256: String?,
        val notes: String?,
    )

    private data class ReleaseAssetInfo(
        val name: String,
        val url: String,
        val sha256: String? = null,
    )

    fun checkAppUpdate() = checkAppUpdate(silent = false)

    fun checkAppUpdate(silent: Boolean) {
        if (_uiState.value.checkingAppUpdate) return
        if (silent) {
            val prefs = getApplication<Application>()
                .getSharedPreferences(PREFS_CACHE_NAME, Context.MODE_PRIVATE)
            val lastCheck = prefs.getLong(KEY_LAST_UPDATE_CHECK_MS, 0L)
            if (lastCheck > 0L && System.currentTimeMillis() - lastCheck < SILENT_UPDATE_MIN_INTERVAL_MS) {
                initialUpdateCheckSucceeded = true
                val cachedVer = prefs.getString(KEY_CACHED_UPDATE_VER, null)?.trim().orEmpty()
                val current = BuildConfig.VERSION_NAME.trim().trimStart('v', 'V')
                if (cachedVer.isNotBlank() && compareSemver(cachedVer, current) > 0) {
                    _uiState.update {
                        it.copy(
                            appUpdateVersion = cachedVer,
                            appUpdateUrl = prefs.getString(KEY_CACHED_UPDATE_URL, null),
                            appUpdateSha256 = prefs.getString(KEY_CACHED_UPDATE_SHA, null),
                            appUpdateNotes = prefs.getString(KEY_CACHED_UPDATE_NOTES, null)?.takeIf { n -> n.isNotBlank() },
                        )
                    }
                }
                return
            }
        }
        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update { it.copy(checkingAppUpdate = true) }
            try {
                val result = runCatching {
                    fetchLatestAndroidReleaseViaApi()
                        .recoverCatching { fetchLatestAndroidReleaseViaAtom() }
                        .getOrThrow()
                }
                result.onSuccess { info ->
                    initialUpdateCheckSucceeded = true
                    val current = BuildConfig.VERSION_NAME.trim().trimStart('v', 'V')
                    val hasNewer = info.version.isNotBlank() && compareSemver(info.version, current) > 0
                    runCatching {
                        val editor = getApplication<Application>()
                            .getSharedPreferences(PREFS_CACHE_NAME, Context.MODE_PRIVATE)
                            .edit()
                            .putLong(KEY_LAST_UPDATE_CHECK_MS, System.currentTimeMillis())
                        if (hasNewer) {
                            editor
                                .putString(KEY_CACHED_UPDATE_VER, info.version)
                                .putString(KEY_CACHED_UPDATE_URL, info.downloadUrl)
                                .putString(KEY_CACHED_UPDATE_SHA, info.sha256)
                                .putString(KEY_CACHED_UPDATE_NOTES, info.notes)
                        } else {
                            editor
                                .remove(KEY_CACHED_UPDATE_VER)
                                .remove(KEY_CACHED_UPDATE_URL)
                                .remove(KEY_CACHED_UPDATE_SHA)
                                .remove(KEY_CACHED_UPDATE_NOTES)
                        }
                        editor.apply()
                    }
                    val isNewNotice = _uiState.value.appUpdateVersion != info.version
                    _uiState.update {
                        it.copy(
                            appUpdateVersion = if (hasNewer) info.version else null,
                            appUpdateUrl = if (hasNewer) info.downloadUrl else null,
                            appUpdateSha256 = if (hasNewer) info.sha256 else null,
                            appUpdateNotes = if (hasNewer) info.notes?.takeIf { n -> n.isNotBlank() } else null,
                            toastMessage = when {
                                hasNewer && (!silent || isNewNotice) ->
                                    msg("Доступно обновление v${info.version}", "Update v${info.version} available")
                                !hasNewer && !silent ->
                                    msg("Установлена последняя версия (v$current)", "You are on the latest version (v$current)")
                                else -> it.toastMessage
                            },
                        )
                    }
                }.onFailure { err ->
                    android.util.Log.w("QzyriumUpdater", "Android app update check failed: ${err.message}")
                    if (!silent) {
                        showToast(msg("Не удалось проверить обновления: ${err.message}", "Update check failed: ${err.message}"))
                    }
                }
            } finally {
                _uiState.update { it.copy(checkingAppUpdate = false) }
            }
        }
    }

    fun downloadAndInstallAppUpdate(
        onReadyToInstall: (java.io.File) -> Unit,
        onFallbackOpenUrl: (String) -> Unit,
    ) {
        val state = _uiState.value
        if (state.downloadingAppUpdate) return
        val downloadUrl = state.appUpdateUrl?.trim().orEmpty()
        if (downloadUrl.isBlank()) return
        if (!downloadUrl.lowercase().endsWith(".apk")) {
            onFallbackOpenUrl(downloadUrl)
            return
        }
        val expectedSha = state.appUpdateSha256?.trim()?.lowercase()
            ?.takeIf { SHA256_HEX_REGEX.matches(it) }
        if (expectedSha == null) {
            showToast(
                msg(
                    "Контрольная сумма SHA-256 отсутствует — скачайте обновление со страницы релизов GitHub",
                    "SHA-256 checksum is missing — please download the update from GitHub Releases",
                ),
            )
            onFallbackOpenUrl(GITHUB_RELEASES_URL)
            return
        }
        viewModelScope.launch(Dispatchers.IO) {
            _uiState.update {
                it.copy(
                    downloadingAppUpdate = true,
                    appUpdateDownloadProgress = 0,
                )
            }
            try {
                val apkFile = downloadVerifiedApk(downloadUrl, expectedSha)
                withContext(Dispatchers.Main) {
                    onReadyToInstall(apkFile)
                }
            } catch (err: Throwable) {
                android.util.Log.w("QzyriumUpdater", "APK download failed: ${err.message}", err)
                showToast(
                    msg(
                        "Ошибка загрузки обновления: ${err.message}",
                        "Update download failed: ${err.message}",
                    ),
                )
            } finally {
                _uiState.update {
                    it.copy(
                        downloadingAppUpdate = false,
                        appUpdateDownloadProgress = null,
                    )
                }
            }
        }
    }

    private fun isAllowedUpdateUrl(url: String): Boolean {
        val parsed = url.toHttpUrlOrNull() ?: return false
        return parsed.scheme.equals("https", ignoreCase = true) &&
            parsed.host.lowercase() in ALLOWED_UPDATE_HOSTS
    }

    private fun downloadVerifiedApk(downloadUrl: String, expectedSha256: String): java.io.File {
        require(SHA256_HEX_REGEX.matches(expectedSha256)) { "Missing or invalid SHA-256 checksum" }
        require(isAllowedUpdateUrl(downloadUrl)) { "Untrusted installer download host" }
        val rawName = downloadUrl.substringAfterLast('/').substringBefore('?').ifBlank { "qzyrium-update.apk" }
        val safeName = rawName.replace(Regex("[^A-Za-z0-9._-]"), "_")
            .let { if (it.lowercase().endsWith(".apk")) it else "$it.apk" }

        val updatesDir = java.io.File(getApplication<Application>().cacheDir, "updates").apply { mkdirs() }
        updatesDir.listFiles()?.forEach { old ->
            if (old.isFile && (old.name.endsWith(".apk") || old.name.endsWith(".part"))) {
                old.delete()
            }
        }
        val partFile = java.io.File(updatesDir, "$safeName.part")
        val finalFile = java.io.File(updatesDir, safeName)

        val dlClientBuilder = NetworkClients.sharedHttpClient.newBuilder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(180, TimeUnit.SECONDS)
            .callTimeout(240, TimeUnit.SECONDS)
            .addNetworkInterceptor { chain ->
                val reqUrl = chain.request().url
                if (!reqUrl.scheme.equals("https", ignoreCase = true) ||
                    reqUrl.host.lowercase() !in ALLOWED_UPDATE_HOSTS
                ) {
                    throw IOException("Blocked update redirect to untrusted host: ${reqUrl.host}")
                }
                chain.proceed(chain.request())
            }
        val proxyPort = activeVpnMixedPort()
        val dlClient = if (proxyPort != null && proxyPort in 1024..65535) {
            dlClientBuilder
                .proxy(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", proxyPort)))
                .build()
        } else {
            dlClientBuilder.build()
        }
        val req = Request.Builder()
            .url(downloadUrl)
            .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
            .build()

        val maxBytes = 250L * 1024L * 1024L
        val digest = java.security.MessageDigest.getInstance("SHA-256")
        try {
            dlClient.newCall(req).execute().use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code}" }
                val body = resp.body ?: error("Empty installer body")
                val total = body.contentLength()
                if (total > maxBytes) error("APK exceeds 250 MiB size limit")
                var downloaded = 0L
                var lastPct = -1
                body.byteStream().use { input ->
                    java.io.FileOutputStream(partFile).use { output ->
                        val buf = ByteArray(32 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            downloaded += n
                            if (downloaded > maxBytes) error("APK exceeds 250 MiB size limit")
                            digest.update(buf, 0, n)
                            output.write(buf, 0, n)
                            if (total > 0L) {
                                val pct = ((downloaded * 100L) / total).toInt().coerceIn(0, 100)
                                if (pct != lastPct && (pct - lastPct >= 2 || pct == 100)) {
                                    lastPct = pct
                                    _uiState.update { it.copy(appUpdateDownloadProgress = pct) }
                                }
                            }
                        }
                        output.flush()
                    }
                }
            }
            val actual = digest.digest().joinToString("") { "%02x".format(java.util.Locale.US, it) }
            if (!actual.equals(expectedSha256, ignoreCase = true)) {
                error("SHA-256 mismatch")
            }
            if (finalFile.exists()) finalFile.delete()
            if (!partFile.renameTo(finalFile)) {
                partFile.copyTo(finalFile, overwrite = true)
                partFile.delete()
            }
            return finalFile
        } catch (t: Throwable) {
            partFile.delete()
            finalFile.delete()
            throw t
        }
    }

    private fun pickAndroidApkAsset(assets: List<ReleaseAssetInfo>): ReleaseAssetInfo? {
        val apks = assets.filter { it.name.lowercase().endsWith(".apk") }
        if (apks.isEmpty()) return null
        val preferredAbi = Build.SUPPORTED_ABIS.firstOrNull { abi ->
            apks.any { it.name.lowercase().contains(abi.lowercase()) }
        }
        return preferredAbi?.let { abi ->
            apks.firstOrNull { it.name.lowercase().contains(abi.lowercase()) }
        }
            ?: apks.firstOrNull { it.name.lowercase().contains("universal") }
    }

    private fun fetchSha256FromSumsAsset(assets: List<ReleaseAssetInfo>, assetName: String): String? {
        val sumsAsset = assets.firstOrNull { a ->
            val lower = a.name.lowercase()
            lower.startsWith("sha256sums") && (lower.contains("android") || lower == "sha256sums")
        } ?: return null
        if (!isAllowedUpdateUrl(sumsAsset.url)) return null
        return runCatching {
            val req = Request.Builder()
                .url(sumsAsset.url)
                .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
                .build()
            executeUpdateRequest(req).use { resp ->
                if (!resp.isSuccessful) return@use null
                val text = resp.body?.string().orEmpty()
                text.lineSequence().firstNotNullOfOrNull { line ->
                    val parts = line.trim().split(Regex("\\s+"))
                    if (parts.size >= 2) {
                        val hash = parts[0].lowercase()
                        val file = parts[1].trimStart('*').removePrefix("./")
                        if (file.equals(assetName, ignoreCase = true) && hash.length == 64 && hash.all { it in '0'..'9' || it in 'a'..'f' }) {
                            hash
                        } else {
                            null
                        }
                    } else {
                        null
                    }
                }
            }
        }.getOrNull()
    }

    private fun fetchLatestAndroidReleaseViaApi(): Result<AndroidReleaseInfo> = runCatching {
        val matching = mutableListOf<JsonObject>()
        for (page in 1..5) {
            val req = Request.Builder()
                .url("https://api.github.com/repos/MISQZY/Qzyrium-clash-Blazing/releases?per_page=100&page=$page")
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
                .build()
            val batch = executeUpdateRequest(req).use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code}" }
                val body = resp.body?.string() ?: error("Empty response")
                json.decodeFromString<JsonArray>(body).mapNotNull { it as? JsonObject }
            }
            matching += batch.filter { rel ->
                val isDraft = (rel["draft"] as? JsonPrimitive)?.booleanOrNull == true
                val isPre = (rel["prerelease"] as? JsonPrimitive)?.booleanOrNull == true
                val tagName = (rel["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()
                !isDraft && !isPre && parseAndroidReleaseVersion(tagName) != null
            }
            if (batch.size < 100 || matching.isNotEmpty()) break
        }
        val latest = matching.maxWithOrNull(Comparator { a, b ->
            val va = parseAndroidReleaseVersion((a["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
            val vb = parseAndroidReleaseVersion((b["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
            compareSemver(va, vb)
        }) ?: return@runCatching AndroidReleaseInfo("", null, null, null)

        val ver = parseAndroidReleaseVersion((latest["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
        val htmlUrl = (latest["html_url"] as? JsonPrimitive)?.contentOrNull
        val notes = (latest["body"] as? JsonPrimitive)?.contentOrNull
        val assets = (latest["assets"] as? JsonArray)
            ?.mapNotNull { it as? JsonObject }
            ?.mapNotNull { a ->
                val name = (a["name"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
                val url = (a["browser_download_url"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
                val digest = (a["digest"] as? JsonPrimitive)?.contentOrNull
                    ?.removePrefix("sha256:")
                    ?.lowercase()
                    ?.takeIf { it.length == 64 }
                ReleaseAssetInfo(name, url, digest)
            }
            .orEmpty()
        val picked = pickAndroidApkAsset(assets)
        val sha = picked?.sha256 ?: picked?.let { fetchSha256FromSumsAsset(assets, it.name) }
        AndroidReleaseInfo(ver, picked?.url ?: htmlUrl, sha, notes)
    }

    private fun fetchLatestAndroidReleaseViaAtom(): AndroidReleaseInfo {
        val repo = "MISQZY/Qzyrium-clash-Blazing"
        val atomReq = Request.Builder()
            .url("https://github.com/$repo/releases.atom")
            .header("Accept", "application/atom+xml, application/xml, text/xml")
            .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
            .build()
        val xml = executeUpdateRequest(atomReq).use { resp ->
            require(resp.isSuccessful) { "Atom HTTP ${resp.code}" }
            resp.body?.string() ?: error("Empty Atom feed")
        }
        val tagRegex = Regex("""href="https://github\.com/[^"/]+/[^"/]+/releases/tag/([^"/?#]+)"""")
        val tags = tagRegex.findAll(xml)
            .map { java.net.URLDecoder.decode(it.groupValues[1].trim(), "UTF-8") }
            .distinct()
            .mapNotNull { tag -> parseAndroidReleaseVersion(tag)?.let { ver -> tag to ver } }
            .toList()
        val (bestTag, bestVer) = tags.maxWithOrNull(Comparator { a, b -> compareSemver(a.second, b.second) })
            ?: return AndroidReleaseInfo("", null, null, null)

        val htmlUrl = "https://github.com/$repo/releases/tag/$bestTag"
        var apkUrl: String? = null
        var apkSha: String? = null
        runCatching {
            val encodedTag = java.net.URLEncoder.encode(bestTag, "UTF-8")
            val expReq = Request.Builder()
                .url("https://github.com/$repo/releases/expanded_assets/$encodedTag")
                .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
                .build()
            val html = executeUpdateRequest(expReq).use { resp ->
                if (!resp.isSuccessful) return@use ""
                resp.body?.string().orEmpty()
            }
            val assetRegex = Regex("""href="(/[^"]+/releases/download/[^"]+)"""")
            val expectedPrefix = "/$repo/releases/download/$bestTag/".lowercase()
            val assets = assetRegex.findAll(html)
                .map { it.groupValues[1] }
                .filter { it.lowercase().startsWith(expectedPrefix) }
                .mapNotNull { path ->
                    val rawName = path.substringAfterLast('/')
                    if (rawName.isBlank()) return@mapNotNull null
                    val decodedName = java.net.URLDecoder.decode(rawName, "UTF-8")
                    ReleaseAssetInfo(decodedName, "https://github.com$path")
                }
                .toList()
            val picked = pickAndroidApkAsset(assets)
            apkUrl = picked?.url
            apkSha = picked?.let { fetchSha256FromSumsAsset(assets, it.name) }
        }
        return AndroidReleaseInfo(bestVer, apkUrl ?: htmlUrl, apkSha, null)
    }

    private fun parseAndroidReleaseVersion(tagName: String): String? {
        val trimmed = tagName.trim()
        if (!trimmed.startsWith("android-v", ignoreCase = true)) return null
        val version = trimmed.substring("android-v".length)
        val parts = version.split('.')
        if (parts.size != 3 || parts.any { it.isEmpty() || it.toIntOrNull() == null }) {
            return null
        }
        return version
    }

    private fun compareSemver(a: String, b: String): Int {
        val pa = a.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
        val pb = b.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
        val len = maxOf(pa.size, pb.size)
        for (i in 0 until len) {
            val va = pa.getOrElse(i) { 0 }
            val vb = pb.getOrElse(i) { 0 }
            if (va != vb) return va.compareTo(vb)
        }
        return 0
    }

    private fun refreshLiveProxiesWithRetry() {
        viewModelScope.launch {
            var (groups, nodes) = apiClient.getProxies()
            if (groups.isEmpty() && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                delay(1000L)
                val retry = apiClient.getProxies()
                groups = retry.first
                nodes = retry.second
            }
            if (groups.isNotEmpty()) {
                _uiState.update { cur ->
                    val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
                        ?: groups.firstOrNull()?.name
                    cur.copy(proxyGroups = groups, proxyNodes = nodes, selectedGroupName = sel)
                }
                recomputeGlobeLocations()
            }
        }
    }

    fun refreshLiveProxies() {
        viewModelScope.launch {
            val (groups, nodes) = apiClient.getProxies()
            if (groups.isNotEmpty()) {
                _uiState.update { cur ->
                    val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
                        ?: groups.firstOrNull()?.name
                    cur.copy(proxyGroups = groups, proxyNodes = nodes, selectedGroupName = sel)
                }
                if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    recomputeGlobeLocations()
                }
            }
        }
    }

    private fun fallbackCountryCode(): String {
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

    private fun fetchDirectOriginIfNeeded() {
        if (globeOriginFetched || _uiState.value.vpn.state == VpnConnectionState.CONNECTED) return
        globeOriginFetched = true
        viewModelScope.launch(Dispatchers.IO) {
            val prefs = getApplication<Application>()
                .getSharedPreferences(PREFS_CACHE_NAME, Context.MODE_PRIVATE)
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

    private fun fetchOriginFromEndpoints(): GlobePoint? {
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

    private fun startDashboardGlobePolling() {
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

    private fun recomputeGlobeLocations(liveConnections: List<ConnectionEntry>? = null) {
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

    fun refreshLiveRules() {
        viewModelScope.launch {
            val rules = apiClient.getRules()
            _uiState.update { it.copy(liveRules = rules) }
        }
    }

    private fun refreshOfflineProxies() {
        offlineProxiesJob?.cancel()
        offlineProxiesJob = viewModelScope.launch(Dispatchers.IO) {
            val activePair = repository.getActiveProfileWithYaml() ?: run {
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    _uiState.update { it.copy(proxyGroups = emptyList(), proxyNodes = emptyMap()) }
                }
                return@launch
            }
            val selectedJson = json.encodeToString(
                kotlinx.serialization.serializer<Map<String, String>>(),
                _uiState.value.settings.selectedGroupProxies,
            )
            val raw = NativeCore.safeParseOfflineProxies(
                profileYaml = activePair.second,
                runDir = repository.runDir.absolutePath,
                selectedJson = selectedJson,
            ) ?: return@launch
            if (!isActive || _uiState.value.vpn.state == VpnConnectionState.CONNECTED) return@launch
            runCatching {
                val root = json.decodeFromString<JsonObject>(raw)
                val groups = (root["groups"] as? JsonArray)?.mapNotNull { el ->
                    val o = el as? JsonObject ?: return@mapNotNull null
                    val name = (o["name"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
                    if (name.isEmpty()) return@mapNotNull null
                    ProxyGroup(
                        name = name,
                        type = (o["group_type"] as? JsonPrimitive)?.contentOrNull
                            ?: (o["type"] as? JsonPrimitive)?.contentOrNull
                            ?: "Selector",
                        now = (o["now"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                        all = (o["all"] as? JsonArray)
                            ?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
                            ?.distinct()
                            ?: emptyList(),
                        icon = (o["icon"] as? JsonPrimitive)?.contentOrNull
                            ?.trim()
                            ?.takeIf { it.isNotEmpty() },
                        hidden = (o["hidden"] as? JsonPrimitive)?.booleanOrNull ?: false,
                    )
                }?.distinctBy { it.name } ?: emptyList()

                val nodes = mutableMapOf<String, ProxyNodeInfo>()
                when (val nodesEl = root["nodes"]) {
                    is JsonArray -> {
                        for (el in nodesEl) {
                            val o = el as? JsonObject ?: continue
                            val name = (o["name"] as? JsonPrimitive)?.contentOrNull ?: continue
                            nodes[name] = ProxyNodeInfo(
                                name = name,
                                type = (o["node_type"] as? JsonPrimitive)?.contentOrNull
                                    ?: (o["type"] as? JsonPrimitive)?.contentOrNull
                                    ?: "",
                                udp = (o["udp"] as? JsonPrimitive)?.booleanOrNull ?: false,
                                delay = (o["delay"] as? JsonPrimitive)?.intOrNull,
                                icon = (o["icon"] as? JsonPrimitive)?.contentOrNull
                                    ?.trim()
                                    ?.takeIf { it.isNotEmpty() },
                            )
                        }
                    }
                    is JsonObject -> {
                        for ((name, el) in nodesEl) {
                            val o = el as? JsonObject ?: continue
                            nodes[name] = ProxyNodeInfo(
                                name = name,
                                type = (o["node_type"] as? JsonPrimitive)?.contentOrNull
                                    ?: (o["type"] as? JsonPrimitive)?.contentOrNull
                                    ?: "",
                                udp = (o["udp"] as? JsonPrimitive)?.booleanOrNull ?: false,
                                delay = (o["delay"] as? JsonPrimitive)?.intOrNull,
                                icon = (o["icon"] as? JsonPrimitive)?.contentOrNull
                                    ?.trim()
                                    ?.takeIf { it.isNotEmpty() },
                            )
                        }
                    }
                    else -> Unit
                }

                if (isActive && _uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    _uiState.update { cur ->
                        val sel = cur.selectedGroupName?.takeIf { n -> groups.any { it.name == n } }
                            ?: groups.firstOrNull()?.name
                        cur.copy(proxyGroups = groups, proxyNodes = nodes.toMap(), selectedGroupName = sel)
                    }
                }
            }
        }
    }

    private fun updateSettings(
        reloadVpn: Boolean = false,
        transform: (AppSettings) -> AppSettings,
    ) {
        var nextSettings: AppSettings? = null
        _uiState.update { cur ->
            val updated = transform(cur.settings)
            nextSettings = updated
            cur.copy(settings = updated)
        }
        val toPersist = nextSettings ?: return
        val vpnNow = _uiState.value.vpn.state
        if (vpnNow != VpnConnectionState.CONNECTED && vpnNow != VpnConnectionState.CONNECTING) {
            apiClient.port = toPersist.controllerPort
        }
        val version = settingsVersion.incrementAndGet()
        viewModelScope.launch(Dispatchers.IO) {
            settingsPersistMutex.withLock {
                if (version > lastPersistedSettingsVersion) {
                    val latestVersion = settingsVersion.get()
                    val latestSettings = _uiState.value.settings
                    repository.saveSettings(latestSettings)
                    lastPersistedSettingsVersion = latestVersion
                }
            }
            if (reloadVpn) {
                val vpnState = _uiState.value.vpn.state
                if (vpnState == VpnConnectionState.CONNECTED || vpnState == VpnConnectionState.CONNECTING) {
                    QzyriumVpnService.reloadVpn(getApplication())
                }
            }
        }
    }

    override fun onCleared() {
        connectionsPollJob?.cancel()
        globePollJob?.cancel()
        globeResolveJob?.cancel()
        logsCollectJob?.cancel()
        offlineProxiesJob?.cancel()
        loadingAppsJob?.cancel()
        serviceCheckJob?.cancel()
        VpnIpcClient.unbind(getApplication())
        tvServer?.stop()
        tvServer = null
        super.onCleared()
    }
}
