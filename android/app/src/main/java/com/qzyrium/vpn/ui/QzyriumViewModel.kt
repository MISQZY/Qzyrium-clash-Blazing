package com.qzyrium.vpn.ui

import android.app.Application
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.SharedPreferences
import android.os.SystemClock
import androidx.compose.runtime.Immutable
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.AppIconManager
import com.qzyrium.vpn.core.BackgroundImageManager
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.core.GeoDatabaseUpdater
import com.qzyrium.vpn.core.NormalizedCropRect
import com.qzyrium.vpn.core.PreparedBackgroundCrop
import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.ProfileAutoTestInspector
import com.qzyrium.vpn.core.ProfileAutoTestSummary
import com.qzyrium.vpn.core.ProfileLogoCache
import com.qzyrium.vpn.core.ServiceCheckRunner
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ConnectionEntry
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
import com.qzyrium.vpn.data.ProxyProviderInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.RuleProviderInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.data.primaryProxyTarget
import com.qzyrium.vpn.data.visibleGroups
import com.qzyrium.vpn.data.isActive
import com.qzyrium.vpn.data.sanitizeLogLevel
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.ui.components.MASCOT_TOUR_STEPS
import com.qzyrium.vpn.vpn.QzyriumAppWidgetProvider
import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import com.qzyrium.vpn.R

sealed interface PendingUpdateAction {
    data class InstallApk(val file: java.io.File) : PendingUpdateAction
    data class OpenUrl(val url: String) : PendingUpdateAction
}

@Immutable
data class RootThemeState(
    val activeThemeId: String = "dark",
    val theme: ThemePreference = ThemePreference.DARK,
    val customThemes: List<CustomThemePack> = emptyList(),
    val language: String = "ru",
    val useDynamicTheme: Boolean = true,
    val seasonalThemes: Boolean = true,
) {
    companion object {
        fun from(state: QzyriumUiState): RootThemeState = RootThemeState(
            activeThemeId = state.settings.activeThemeId,
            theme = state.settings.theme,
            customThemes = state.customThemes,
            language = state.settings.language,
            useDynamicTheme = state.settings.useDynamicTheme,
            seasonalThemes = state.settings.seasonalThemes,
        )
    }
}

internal fun Flow<QzyriumUiState>.asRootThemeStateFlow(): Flow<RootThemeState> =
    map(RootThemeState::from).distinctUntilChanged()

@Immutable
data class ConnectionsSnapshot(
    val items: List<ConnectionEntry> = emptyList(),
    val downloadTotal: Long = 0L,
    val uploadTotal: Long = 0L,
)

@Immutable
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
    val manualDelayProbeCount: Long = 0L,
    val autoTestSummary: ProfileAutoTestSummary = ProfileAutoTestSummary(),
    val serviceCheckOpen: Boolean = false,
    val serviceCheckRunning: Boolean = false,
    val serviceCheckTab: String = "geocheck", // "geocheck" | "default"
    val serviceCheckIp: ExitIpInfo? = null,
    val serviceCheckResults: List<ServiceCheckResultItem> = emptyList(),
    val providersModalOpen: Boolean = false,
    val providersLoading: Boolean = false,
    val proxyProviders: List<ProxyProviderInfo> = emptyList(),
    val ruleProviders: List<RuleProviderInfo> = emptyList(),
    val updatingProxyProviders: Set<String> = emptySet(),
    val updatingRuleProviders: Set<String> = emptySet(),
    val geoFileSizes: Map<GeoDatabaseKind, Long> = emptyMap(),
    val geoUpdatingKinds: Set<GeoDatabaseKind> = emptySet(),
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
    val tourOpen: Boolean = false,
    val tourStep: Int = 0,
    val appUpdateVersion: String? = null,
    val appUpdateUrl: String? = null,
    val appUpdateSha256: String? = null,
    val appUpdateNotes: String? = null,
    val pendingBackgroundCrop: PreparedBackgroundCrop? = null,
    val backgroundLoading: Boolean = false,
) {
    val activeProfile: ProfileItem?
        get() = profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()

    fun visibleProxyGroups(respectGlobalMode: Boolean = true): List<ProxyGroup> =
        proxyGroups.visibleGroups(if (respectGlobalMode) settings.mode else RoutingMode.RULE)

    fun primaryProxyGroup(): ProxyGroup? {
        val visible = visibleProxyGroups(respectGlobalMode = false)
        return visible.firstOrNull { it.type.equals("Selector", ignoreCase = true) }
            ?: visible.firstOrNull()
            ?: proxyGroups.firstOrNull()
    }

    val primaryProxyTarget: String
        get() = proxyGroups.primaryProxyTarget(RoutingMode.RULE)
}

class QzyriumViewModel(application: Application) : AndroidViewModel(application) {

    companion object {
        internal const val PREFS_CACHE_NAME = "qzyrium_power_cache"
    }

    internal val repository = AppRepository(application.applicationContext)
    internal val apiClient = MihomoApiClient()
    internal val json: Json get() = JsonFormats.Default
    internal val cachePrefs: SharedPreferences by lazy {
        getApplication<Application>().getSharedPreferences(PREFS_CACHE_NAME, Context.MODE_PRIVATE)
    }

    internal val _uiState = MutableStateFlow(QzyriumUiState())
    val uiState: StateFlow<QzyriumUiState> = _uiState.asStateFlow()

    val rootThemeState: StateFlow<RootThemeState> = _uiState
        .asRootThemeStateFlow()
        .stateIn(
            scope = viewModelScope,
            started = SharingStarted.Eagerly,
            initialValue = RootThemeState(),
        )

    internal val _connectionsState = MutableStateFlow(ConnectionsSnapshot())
    val connectionsState: StateFlow<ConnectionsSnapshot> = _connectionsState.asStateFlow()

    internal val _globeLocations = MutableStateFlow(GlobeLocations())
    val globeLocations: StateFlow<GlobeLocations> = _globeLocations.asStateFlow()

    internal val _liveRules = MutableStateFlow<List<RuleEntry>>(emptyList())
    val liveRules: StateFlow<List<RuleEntry>> = _liveRules.asStateFlow()

    private val _liveBackgroundBlur = MutableStateFlow<Int?>(null)
    val liveBackgroundBlur: StateFlow<Int?> = _liveBackgroundBlur.asStateFlow()

    private val _logs = MutableStateFlow<List<LogEntry>>(emptyList())
    val logs: StateFlow<List<LogEntry>> = _logs.asStateFlow()

    @Volatile
    internal var appInForeground: Boolean = true

    internal val tvServerMutex = Mutex()
    internal val settingsPersistMutex = Mutex()
    internal val rulesPersistMutex = Mutex()
    internal val profileMutationMutex = Mutex()
    internal val updateActionsChannel = Channel<PendingUpdateAction>(Channel.BUFFERED)
    val updateActions: Flow<PendingUpdateAction> = updateActionsChannel.receiveAsFlow()
    internal val fallbackIoScope = kotlinx.coroutines.CoroutineScope(
        kotlinx.coroutines.SupervisorJob() + Dispatchers.IO,
    )
    private val settingsCoalescerLazy = lazy {
        SettingsPersistCoalescer(
            scope = viewModelScope,
            persistMutex = settingsPersistMutex,
            saveLatest = { latest -> repository.saveSettings(latest) },
            latestSettings = { _uiState.value.settings },
            isVpnActive = { _uiState.value.vpn.state.isActive },
            reloadVpn = { QzyriumVpnService.reloadVpn(getApplication()) },
            ioDispatcher = Dispatchers.IO,
            fallbackScope = fallbackIoScope,
        )
    }
    internal val settingsCoalescer: SettingsPersistCoalescer
        get() = settingsCoalescerLazy.value
    internal val rulesSaveVersions = ConcurrentHashMap<String, AtomicLong>()
    internal val proxySelectJobs = ConcurrentHashMap<String, Job>()
    internal val proxyDelayRunner = BoundedProxyDelayRunner()
    internal var allGroupsDelayJob: Job? = null
    internal val groupDelayJobs = ConcurrentHashMap<String, Job>()
    internal val autoProbedGlobeNodes: MutableSet<String> = ConcurrentHashMap.newKeySet()
    internal val manualDelayProbeCount = AtomicLong(0L)
    internal val activeImportCount = AtomicInteger(0)

    @Volatile
    internal var tvServer: TvWebImportServer? = null
    internal var connectionsPollJob: Job? = null
    internal var globePollJob: Job? = null
    internal var globeResolveJob: Job? = null
    internal var logsCollectJob: Job? = null
    internal var offlineProxiesJob: Job? = null
    internal var loadingAppsJob: Job? = null
    internal var serviceCheckJob: Job? = null
    internal var providersLoadJob: Job? = null
    internal var liveRulesJob: Job? = null
    internal var liveProxiesJob: Job? = null
    internal var routingModeJob: Job? = null
    internal var delayedUpdateCheckJob: Job? = null
    internal val autoUpdateLock = Any()
    internal var autoUpdateJob: Job? = null
    internal var autoTestSummaryJob: Job? = null
    internal val rulesReloadLock = Any()
    internal var rulesReloadJob: Job? = null
    @Volatile
    internal var pendingRulesReloadProfileId: String? = null

    internal fun flushPendingRulesReloadNow() {
        val pendingProfileId = synchronized(rulesReloadLock) {
            val hadJob = rulesReloadJob?.isActive == true
            rulesReloadJob?.cancel()
            rulesReloadJob = null
            val profileId = pendingRulesReloadProfileId
            pendingRulesReloadProfileId = null
            if (hadJob || profileId != null) profileId else null
        }
        if (pendingProfileId != null &&
            _uiState.value.vpn.state.isActive &&
            _uiState.value.activeProfileId == pendingProfileId
        ) {
            QzyriumVpnService.reloadVpn(getApplication())
        }
    }

    internal val autoUpdateRanThisForegroundSession = java.util.concurrent.atomic.AtomicBoolean(false)

    @Volatile
    internal var lastConnectedSessionKey: String? = null
    @Volatile
    internal var cachedGlobeOrigin: GlobePoint? = null
    @Volatile
    internal var globeOriginFetched: Boolean = false
    @Volatile
    internal var cachedProfileYaml: Pair<String, String>? = null
    @Volatile
    internal var lastGlobeResolveSignature: Int = 0
    @Volatile
    internal var dashboardGlobeVisible: Boolean = true
    internal val globeUnchangedPolls = AtomicInteger(0)
    @Volatile
    internal var initialUpdateCheckSucceeded: Boolean = false

    @Volatile
    internal var pendingBackupPassword: String? = null
    @Volatile
    internal var pendingBackupRequireEncryption: Boolean = false

    fun prepareBackupExport(password: String) {
        pendingBackupPassword = password.takeIf { it.isNotEmpty() }
        pendingBackupRequireEncryption = password.isNotEmpty()
    }

    fun prepareBackupImport(password: String) {
        pendingBackupPassword = password.takeIf { it.isNotEmpty() }
        pendingBackupRequireEncryption = false
    }

    fun clearPendingBackup() {
        pendingBackupPassword = null
        pendingBackupRequireEncryption = false
    }

    init {
        loadInitialData()
        observeVpnService()
    }

    internal fun activeVpnMixedPort(): Int? {
        val st = _uiState.value
        return if (st.vpn.state == VpnConnectionState.CONNECTED) st.settings.mixedPort else null
    }

    internal fun isRu(): Boolean = _uiState.value.settings.language.startsWith("ru", ignoreCase = true)

    internal fun str(@androidx.annotation.StringRes id: Int, vararg args: Any): String {
        val res = localizedContext(getApplication(), if (isRu()) "ru" else "en").resources
        return if (args.isEmpty()) res.getString(id) else res.getString(id, *args)
    }

    internal fun invalidateProfileYamlCache(
        clearGlobeSignature: Boolean = false,
        refreshSummary: Boolean = true,
    ) {
        cachedProfileYaml = null
        if (clearGlobeSignature) {
            lastGlobeResolveSignature = 0
        }
        if (refreshSummary) {
            refreshAutoTestSummary()
        }
    }

    internal fun refreshAutoTestSummary() {
        autoTestSummaryJob?.cancel()
        autoTestSummaryJob = viewModelScope.launch(Dispatchers.IO) {
            val st = _uiState.value
            val active = st.activeProfile
            if (active == null) {
                _uiState.update { it.copy(autoTestSummary = ProfileAutoTestSummary()) }
                return@launch
            }
            val yaml = repository.readProfileYaml(active.id).orEmpty()
            if (yaml.isBlank()) {
                _uiState.update { it.copy(autoTestSummary = ProfileAutoTestSummary()) }
                return@launch
            }
            val rendered = NativeCore.safeBuildActiveConfig(
                profileYaml = yaml,
                settings = st.settings,
                customRules = active.customRules,
            ).getOrDefault(yaml)
            val summary = ProfileAutoTestInspector.inspectRenderedYaml(rendered)
            if (isActive && _uiState.value.activeProfile?.id == active.id) {
                _uiState.update { it.copy(autoTestSummary = summary) }
            }
        }
    }

    internal fun reloadVpnOrRefreshOffline(
        shouldReloadWhenActive: Boolean = true,
        stopIfNoActiveProfile: Boolean = false,
        activeProfileId: String? = _uiState.value.activeProfileId,
    ) {
        if (_uiState.value.vpn.state.isActive) {
            if (shouldReloadWhenActive) {
                if (stopIfNoActiveProfile && activeProfileId == null) {
                    QzyriumVpnService.stopVpn(getApplication())
                } else {
                    QzyriumVpnService.reloadVpn(getApplication())
                }
            }
        } else {
            refreshOfflineProxies()
        }
    }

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
                val geoSizes = GeoDatabaseUpdater.inspectGeoFileSizes(repository.runDir)
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    apiClient.port = settings.controllerPort
                }
                _uiState.update { cur ->
                    val effectiveSettings = if (settingsCoalescer.currentVersion > 0L) cur.settings else settings
                    val shouldAutoStartTour = !effectiveSettings.tourCompleted && profiles.isEmpty()
                    cur.copy(
                        initialDataLoaded = true,
                        settings = effectiveSettings,
                        customThemes = customThemes,
                        profiles = profiles,
                        activeProfileId = activeId,
                        coreVersion = coreVer,
                        geoFileSizes = geoSizes,
                        tourOpen = cur.tourOpen || shouldAutoStartTour,
                        tourStep = if (shouldAutoStartTour && !cur.tourOpen) 0 else cur.tourStep,
                    )
                }
                if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                    refreshOfflineProxies()
                    fetchDirectOriginIfNeeded()
                } else if (appInForeground && _uiState.value.activeDestination == NavDestination.DASHBOARD) {
                    startDashboardGlobePolling()
                }
                checkAppUpdate(silent = true)
                maybeAutoUpdateStaleProfiles()
                refreshAutoTestSummary()
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (t: Throwable) {
                android.util.Log.e("QzyriumViewModel", "Failed to load initial data", t)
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
                    autoProbedGlobeNodes.clear()
                    ProfileLogoCache.clearFailed()
                    refreshLiveProxiesWithRetry()
                    refreshMihomoVersion()
                    refreshGeoFileSizes()
                    if (appInForeground && !initialUpdateCheckSucceeded) {
                        delayedUpdateCheckJob?.cancel()
                        delayedUpdateCheckJob = viewModelScope.launch(Dispatchers.IO) {
                            delay(3000L)
                            if (appInForeground && !initialUpdateCheckSucceeded) {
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
                    autoProbedGlobeNodes.clear()
                    cancelAllDelayTests()
                    connectionsPollJob?.cancel()
                    connectionsPollJob = null
                    globePollJob?.cancel()
                    globePollJob = null
                    serviceCheckJob?.cancel()
                    serviceCheckJob = null
                    providersLoadJob?.cancel()
                    providersLoadJob = null
                    _connectionsState.value = ConnectionsSnapshot()
                    _liveRules.value = emptyList()
                    _globeLocations.value = GlobeLocations(origin = cachedGlobeOrigin)
                    _uiState.update {
                        it.copy(
                            serviceCheckIp = null,
                            serviceCheckRunning = false,
                            serviceCheckResults = emptyList(),
                            providersModalOpen = false,
                            providersLoading = false,
                            proxyProviders = emptyList(),
                            ruleProviders = emptyList(),
                            updatingProxyProviders = emptySet(),
                            updatingRuleProviders = emptySet(),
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
            var lastEmitMs = 0L
            VpnIpcClient.logs.collectLatest { list ->
                if (_uiState.value.logsPaused) return@collectLatest
                val elapsed = SystemClock.elapsedRealtime() - lastEmitMs
                val waitMs = (200L - elapsed).coerceAtLeast(0L)
                if (waitMs > 0L && list.isNotEmpty()) {
                    delay(waitMs)
                }
                if (!_uiState.value.logsPaused) {
                    _logs.value = list
                    lastEmitMs = SystemClock.elapsedRealtime()
                }
            }
        }
    }

    private fun stopLogsCollection() {
        logsCollectJob?.cancel()
        logsCollectJob = null
        VpnIpcClient.setLogsSubscribed(false)
    }

    private fun syncTrafficSubscription() {
        VpnIpcClient.setTrafficSubscribed(
            appInForeground && _uiState.value.activeDestination == NavDestination.DASHBOARD,
        )
    }

    fun onAppForegroundChanged(inForeground: Boolean) {
        appInForeground = inForeground
        if (inForeground) {
            syncTrafficSubscription()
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
            if (_uiState.value.initialDataLoaded) {
                maybeAutoUpdateStaleProfiles()
            }
        } else {
            autoUpdateRanThisForegroundSession.set(false)
            synchronized(autoUpdateLock) {
                autoUpdateJob?.cancel()
                autoUpdateJob = null
            }
            providersLoadJob?.cancel()
            providersLoadJob = null
            stopTvWebImport()
            connectionsPollJob?.cancel()
            connectionsPollJob = null
            globePollJob?.cancel()
            globePollJob = null
            globeResolveJob?.cancel()
            globeResolveJob = null
            offlineProxiesJob?.cancel()
            offlineProxiesJob = null
            loadingAppsJob?.cancel()
            loadingAppsJob = null
            serviceCheckJob?.cancel()
            serviceCheckJob = null
            liveRulesJob?.cancel()
            liveRulesJob = null
            liveProxiesJob?.cancel()
            liveProxiesJob = null
            delayedUpdateCheckJob?.cancel()
            delayedUpdateCheckJob = null
            cancelAllDelayTests()
            stopLogsCollection()
            syncTrafficSubscription()
            flushPendingRulesReloadNow()
            if (settingsCoalescerLazy.isInitialized()) {
                settingsCoalescer.flushPendingReloadNow()
            }
            invalidateProfileYamlCache(refreshSummary = false)
            VpnIpcClient.unbind(getApplication())
            // Release transient UI lists and idle HTTP sockets while backgrounded to minimize RAM.
            // Preserve paused logs and open modals so brief backgrounding doesn't discard user context.
            if (!_uiState.value.logsPaused) {
                _logs.value = emptyList()
            }
            _connectionsState.update {
                if (it.items.isNotEmpty()) it.copy(items = emptyList()) else it
            }
            _liveRules.value = emptyList()
            _uiState.update {
                it.copy(
                    loadingInstalledApps = false,
                    serviceCheckRunning = false,
                    providersLoading = false,
                )
            }
            viewModelScope.launch(Dispatchers.IO) {
                apiClient.evictIdleConnections()
                NetworkClients.evictSharedPool()
                BackgroundImageManager.clearMemory()
            }
        }
    }

    fun onTrimMemory(level: Int) {
        if (level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) {
            if (_uiState.value.activeDestination != NavDestination.LOGS) {
                _logs.value = emptyList()
            }
            invalidateProfileYamlCache(refreshSummary = false)
            val dropCrop = level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND
            if (_uiState.value.activeDestination != NavDestination.CONNECTIONS) {
                _connectionsState.update {
                    if (it.items.isNotEmpty()) it.copy(items = emptyList()) else it
                }
            }
            if (_uiState.value.activeDestination != NavDestination.RULES) {
                _liveRules.value = emptyList()
            }
            _uiState.update {
                it.copy(
                    installedApps = emptyList(),
                    pendingBackgroundCrop = if (dropCrop) null else it.pendingBackgroundCrop,
                )
            }
            viewModelScope.launch(Dispatchers.IO) {
                apiClient.evictIdleConnections()
                NetworkClients.evictSharedPool()
                BackgroundImageManager.clearMemory()
                ProfileLogoCache.clearMemory()
            }
        }
    }

    fun selectDestination(dest: NavDestination) {
        _uiState.update { it.copy(activeDestination = dest) }
        syncTrafficSubscription()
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
            if (_logs.value.isNotEmpty()) {
                _logs.value = emptyList()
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
                    if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                        _connectionsState.value = ConnectionsSnapshot(
                            items = items,
                            downloadTotal = dl,
                            uploadTotal = ul,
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
            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
            _connectionsState.value = ConnectionsSnapshot(
                items = items,
                downloadTotal = dl,
                uploadTotal = ul,
            )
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

    fun openAndRunServiceCheck(
        presetGroup: String = _uiState.value.serviceCheckTab,
        preserveIp: Boolean = false,
    ) {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
            showToast(str(R.string.vm_connect_vpn_first_to_run_service))
            return
        }
        val normalizedTab = if (presetGroup.equals("default", ignoreCase = true)) "default" else "geocheck"
        _uiState.update {
            it.copy(
                serviceCheckOpen = true,
                serviceCheckRunning = true,
                serviceCheckTab = normalizedTab,
                serviceCheckIp = if (preserveIp) it.serviceCheckIp else null,
                serviceCheckResults = emptyList(),
            )
        }
        val port = _uiState.value.settings.mixedPort
        serviceCheckJob?.cancel()
        lateinit var currentJob: Job
        currentJob = viewModelScope.launch {
            try {
                val (ip, results) = ServiceCheckRunner.runChecks(port, normalizedTab)
                if (isActive &&
                    serviceCheckJob === currentJob &&
                    _uiState.value.vpn.state == VpnConnectionState.CONNECTED &&
                    _uiState.value.serviceCheckOpen &&
                    _uiState.value.serviceCheckTab == normalizedTab
                ) {
                    _uiState.update {
                        it.copy(
                            serviceCheckIp = if (preserveIp) (ip ?: it.serviceCheckIp) else ip,
                            serviceCheckResults = results,
                        )
                    }
                }
            } finally {
                if (serviceCheckJob === currentJob) {
                    serviceCheckJob = null
                    _uiState.update { it.copy(serviceCheckRunning = false) }
                }
            }
        }
        serviceCheckJob = currentJob
    }

    fun selectServiceCheckTab(tab: String) {
        val normalized = if (tab.equals("default", ignoreCase = true)) "default" else "geocheck"
        if (_uiState.value.serviceCheckTab == normalized && !_uiState.value.serviceCheckRunning && _uiState.value.serviceCheckResults.isNotEmpty()) {
            return
        }
        openAndRunServiceCheck(normalized, preserveIp = true)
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
        val previousMode = _uiState.value.settings.mode
        updateSettings { it.copy(mode = mode) }
        if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            VpnIpcClient.notifyModeChanged(mode)
            routingModeJob?.cancel()
            routingModeJob = viewModelScope.launch {
                val ok = apiClient.setMode(mode)
                if (!isActive) return@launch
                if (ok) {
                    globeUnchangedPolls.set(0)
                    recomputeGlobeLocations()
                } else if (_uiState.value.settings.mode == mode && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    updateSettings { it.copy(mode = previousMode) }
                    VpnIpcClient.notifyModeChanged(previousMode)
                    showToast(
                        str(R.string.vm_failed_to_switch_routing_mode),
                    )
                }
            }
        } else {
            routingModeJob?.cancel()
            routingModeJob = null
        }
    }

    fun setDashboardGlobeVisible(visible: Boolean) = performSetDashboardGlobeVisible(visible)

    fun toggleLogsPaused() {
        val nextPaused = !_uiState.value.logsPaused
        if (_uiState.value.activeDestination == NavDestination.LOGS && appInForeground) {
            VpnIpcClient.setLogsSubscribed(!nextPaused)
        }
        _uiState.update { it.copy(logsPaused = nextPaused) }
        if (!nextPaused) {
            val live = VpnIpcClient.logs.value
            if (live.isNotEmpty()) {
                _logs.value = live
            }
        }
    }

    fun clearLogs() {
        VpnIpcClient.clearLogs()
        _logs.value = emptyList()
    }

    private fun refreshMihomoVersion() {
        viewModelScope.launch {
            val ver = apiClient.getVersion()
            if (!ver.isNullOrBlank()) {
                _uiState.update { it.copy(mihomoVersion = ver) }
            }
        }
    }

    // --- Profiles & TV Import (ViewModelProfilesExt.kt) ---
    fun selectProfile(profileId: String) = performSelectProfile(profileId)
    fun deleteProfile(profileId: String) = performDeleteProfile(profileId)
    suspend fun readProfileYamlAsync(profileId: String): String = performReadProfileYamlAsync(profileId)
    suspend fun saveProfileYamlChecked(profileId: String, yaml: String): String? = performSaveProfileYamlChecked(profileId, yaml)
    fun saveProfileYaml(profileId: String, yaml: String) {
        viewModelScope.launch { saveProfileYamlChecked(profileId, yaml) }
    }
    fun importSubscription(
        url: String,
        name: String?,
        sendHwid: Boolean = false,
        includeAutoGroup: Boolean? = null,
    ) = performImportSubscription(url, name, sendHwid, includeAutoGroup)
    fun importLocalYaml(
        name: String,
        yaml: String,
        includeAutoGroup: Boolean? = null,
    ) = performImportLocalYaml(name, yaml, includeAutoGroup)
    fun refreshProfile(profile: ProfileItem) = performRefreshProfile(profile)
    suspend fun updateProfileChecked(
        profileId: String,
        name: String,
        url: String?,
        updateIntervalHours: Int?,
        sendHwid: Boolean,
    ): String? = performUpdateProfileChecked(profileId, name, url, updateIntervalHours, sendHwid)
    fun handleDeepLink(rawUri: String) = performHandleDeepLink(rawUri)
    fun dismissPendingDeepLink() {
        _uiState.update { it.copy(pendingDeepLinkUrl = null, pendingDeepLinkName = null) }
    }
    fun startTvWebImport() = performStartTvWebImport()
    fun stopTvWebImport() = performStopTvWebImport()

    // --- Proxies & Latency Testing (ViewModelProxiesExt.kt) ---
    fun selectProxyGroup(groupName: String) {
        _uiState.update { it.copy(selectedGroupName = groupName) }
    }
    fun selectProxyNode(groupName: String, nodeName: String) = performSelectProxyNode(groupName, nodeName)
    fun testGroupDelays(groupName: String) = performTestGroupDelays(groupName)
    fun testAllGroupsDelays() = performTestAllGroupsDelays()
    fun cancelAllDelayTests() = performCancelAllDelayTests()
    fun refreshLiveProxies() = performRefreshLiveProxies()
    fun openProvidersModal() = performOpenProvidersModal()
    fun closeProvidersModal() = performCloseProvidersModal()
    fun refreshProvidersList() = performRefreshProvidersList()
    fun refreshProxyProvider(name: String) = performRefreshProxyProvider(name)
    fun refreshRuleProvider(name: String) = performRefreshRuleProvider(name)

    // --- Rules (ViewModelRulesExt.kt) ---
    fun toggleRulePreset(presetId: String, specs: List<Triple<String, String, String>>) = performToggleRulePreset(presetId, specs)
    fun addCustomRule(action: String, ruleType: String, payload: String, target: String): Boolean =
        performAddCustomRule(action, ruleType, payload, target)
    fun updateCustomRule(ruleId: String, ruleType: String, payload: String, target: String, position: String): Boolean =
        performUpdateCustomRule(ruleId, ruleType, payload, target, position)
    fun toggleCustomRule(ruleId: String) = performToggleCustomRule(ruleId)
    fun removeCustomRule(ruleId: String) = performRemoveCustomRule(ruleId)
    fun toggleBaseRule(rule: VisualRuleItem) = performToggleBaseRule(rule)
    fun overrideBaseRule(rule: VisualRuleItem, newTarget: String, enabled: Boolean) =
        performOverrideBaseRule(rule, newTarget, enabled)
    suspend fun loadMergedProfileRulesAsync(profileId: String): List<VisualRuleItem> =
        performLoadMergedProfileRulesAsync(profileId)
    fun refreshLiveRules() = performRefreshLiveRules()

    // --- Settings, Themes, Backup & Apps (ViewModelSettingsExt.kt) ---
    fun setLanguage(lang: String) = updateSettings { it.copy(language = lang) }
    fun setTheme(pref: ThemePreference) = updateSettings {
        val id = when (pref) {
            ThemePreference.DARK -> "dark"
            ThemePreference.LIGHT -> "light"
            ThemePreference.SYSTEM -> "system"
        }
        it.copy(theme = pref, activeThemeId = id)
    }
    fun selectThemeId(themeId: String) = performSelectThemeId(themeId)
    fun setSeasonalThemes(enabled: Boolean) = updateSettings { it.copy(seasonalThemes = enabled) }
    fun dismissSeasonalGreeting(key: String) = updateSettings { cur ->
        if (cur.dismissedSeasonalGreetings.contains(key)) {
            cur
        } else {
            val next = (cur.dismissedSeasonalGreetings + key).distinct().sorted().takeLast(16)
            cur.copy(dismissedSeasonalGreetings = next)
        }
    }

    fun startTour() {
        selectDestination(NavDestination.DASHBOARD)
        _uiState.update { it.copy(tourOpen = true, tourStep = 0) }
    }

    fun nextTourStep() {
        val cur = _uiState.value
        val next = cur.tourStep + 1
        if (next < MASCOT_TOUR_STEPS.size) {
            selectDestination(MASCOT_TOUR_STEPS[next].destination)
            _uiState.update { it.copy(tourStep = next) }
        } else {
            closeTour()
        }
    }

    fun prevTourStep() {
        val cur = _uiState.value
        val prev = (cur.tourStep - 1).coerceAtLeast(0)
        selectDestination(MASCOT_TOUR_STEPS[prev].destination)
        _uiState.update { it.copy(tourStep = prev) }
    }

    fun closeTour() {
        _uiState.update { it.copy(tourOpen = false) }
        updateSettings { cur ->
            if (cur.tourCompleted) cur else cur.copy(tourCompleted = true)
        }
    }
    fun setUseDynamicTheme(enabled: Boolean) = updateSettings { it.copy(useDynamicTheme = enabled) }
    fun selectAppIcon(iconId: String) = performSelectAppIcon(iconId)
    fun prepareCustomBackgroundFromUri(uri: android.net.Uri) = performPrepareCustomBackground(uri)
    fun applyCustomBackgroundCrop(crop: NormalizedCropRect) = performApplyCustomBackgroundCrop(crop)
    fun cancelCustomBackgroundCrop() {
        _uiState.update { it.copy(pendingBackgroundCrop = null) }
    }
    fun clearCustomBackground() = performClearCustomBackground()
    fun setBackgroundEnabled(enabled: Boolean) = updateSettings { it.copy(backgroundEnabled = enabled) }
    fun setGlobeTwinkle(enabled: Boolean) = updateSettings { it.copy(globeTwinkle = enabled) }
    fun setBackgroundBlur(blurPx: Int, persist: Boolean = true) {
        val clamped = blurPx.coerceIn(0, MAX_BACKGROUND_BLUR)
        if (persist) {
            _liveBackgroundBlur.value = null
            if (_uiState.value.settings.backgroundBlur != clamped) {
                updateSettings { it.copy(backgroundBlur = clamped) }
            }
        } else if (_liveBackgroundBlur.value != clamped) {
            // Live preview during slider drag via isolated StateFlow: zero disk I/O and zero MainActivity/Scaffold recomposition.
            _liveBackgroundBlur.value = clamped
        }
    }
    fun clearLiveBackgroundBlur() {
        _liveBackgroundBlur.value = null
    }
    fun setLogLevel(level: String) {
        val normalized = sanitizeLogLevel(level)
        if (_uiState.value.settings.logLevel != normalized) {
            updateSettings(reloadVpn = true) { it.copy(logLevel = normalized) }
        }
    }
    suspend fun buildActiveConfigPreviewAsync(): Result<String> = withContext(Dispatchers.IO) {
        val st = _uiState.value
        val active = st.activeProfile ?: return@withContext Result.failure(
            IllegalStateException(str(R.string.vm_no_active_profile_selected)),
        )
        val yaml = repository.readProfileYaml(active.id) ?: return@withContext Result.failure(
            IllegalStateException(str(R.string.vm_could_not_read_profile_yaml)),
        )
        NativeCore.safeBuildActiveConfig(
            profileYaml = yaml,
            settings = st.settings,
            customRules = active.customRules,
        )
    }
    fun importCustomThemeJson(rawJson: String) = performImportCustomThemeJson(rawJson)
    fun deleteCustomTheme(id: String) = performDeleteCustomTheme(id)
    fun sampleThemeTemplateJson(): String = repository.sampleThemeTemplateJson()
    fun setEnableTun(enabled: Boolean) {
        updateSettings(reloadVpn = true) { it.copy(enableTun = enabled) }
        QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
    }
    fun setTunEngine(engine: com.qzyrium.vpn.data.TunEngine) =
        updateSettings(reloadVpn = _uiState.value.settings.enableTun) { it.copy(tunEngine = engine) }
    fun setTunStack(stack: com.qzyrium.vpn.data.TunStack) =
        updateSettings(
            reloadVpn = _uiState.value.settings.enableTun &&
                _uiState.value.settings.tunEngine == com.qzyrium.vpn.data.TunEngine.MIHOMO_DIRECT,
        ) { it.copy(tunStack = stack) }
    fun setIpv6(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(ipv6 = enabled) }
    fun setAllowLan(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(allowLan = enabled) }
    fun setAutoConnectOnBoot(enabled: Boolean) = updateSettings { it.copy(autoConnectOnBoot = enabled) }
    fun setAutoUpdateProfiles(enabled: Boolean) = updateSettings { it.copy(autoUpdateProfiles = enabled) }
    fun setUriImportAutoGroup(enabled: Boolean) = updateSettings { it.copy(uriImportAutoGroup = enabled) }
    fun setAutoTestIntervalSec(seconds: Int) {
        updateSettings(reloadVpn = true) {
            it.copy(autoTestIntervalSec = seconds.coerceIn(300, 86_400))
        }
        refreshAutoTestSummary()
    }
    fun setAutoTestMaxNodes(maxNodes: Int) {
        updateSettings(reloadVpn = true) {
            it.copy(autoTestMaxNodes = maxNodes.coerceIn(0, 500))
        }
        refreshAutoTestSummary()
    }
    fun setTvOverscan(enabled: Boolean) = updateSettings { it.copy(tvOverscanPadding = enabled) }
    fun setSplitTunnelMode(mode: SplitTunnelMode) = updateSettings(
        reloadVpn = _uiState.value.settings.enableTun,
    ) { it.copy(splitTunnelMode = mode) }
    fun setDnsOverride(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(dnsOverrideEnabled = enabled) }
    fun setDnsFakeIp(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(dnsFakeIp = enabled) }
    fun setSnifferOverride(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(snifferOverrideEnabled = enabled) }
    fun setSnifferEnabled(enabled: Boolean) = updateSettings(reloadVpn = true) { it.copy(snifferEnabled = enabled) }
    fun setDashboardSheetCollapsed(collapsed: Boolean) = updateSettings { it.copy(dashboardSheetCollapsed = collapsed) }
    fun updateNetworkPorts(
        mixedPort: Int,
        controllerPort: Int,
        delayUrl: String,
        userAgent: String,
        delayTimeoutMs: Int = _uiState.value.settings.delayTestTimeoutMs,
    ): Boolean = performUpdateNetworkPorts(mixedPort, controllerPort, delayUrl, userAgent, delayTimeoutMs)
    fun setGeoDownloadMirror(mirror: String): Boolean = performSetGeoDownloadMirror(mirror)
    suspend fun exportBackupJsonAsync(password: String? = null): String =
        performExportBackupJsonAsync(password)
    fun importBackupJson(raw: String, password: String? = null) =
        performImportBackupJson(raw, password)
    fun updateGeoDatabase(kind: GeoDatabaseKind) = performUpdateGeoDatabase(kind)
    fun refreshGeoFileSizes() = performRefreshGeoFileSizes()
    fun toggleSplitTunnelPackage(pkg: String) = performToggleSplitTunnelPackage(pkg)
    fun setSplitTunnelPackages(packages: Set<String>) = performSetSplitTunnelPackages(packages)
    fun loadInstalledApps() = performLoadInstalledApps()

    // --- App Updates (ViewModelUpdaterExt.kt) ---
    fun checkAppUpdate() = checkAppUpdate(silent = false)
    fun checkAppUpdate(silent: Boolean) = performCheckAppUpdate(silent)
    fun downloadAndInstallAppUpdate() = performDownloadAndInstallAppUpdate()

    override fun onCleared() {
        connectionsPollJob?.cancel()
        globePollJob?.cancel()
        globeResolveJob?.cancel()
        logsCollectJob?.cancel()
        offlineProxiesJob?.cancel()
        loadingAppsJob?.cancel()
        serviceCheckJob?.cancel()
        providersLoadJob?.cancel()
        liveRulesJob?.cancel()
        liveProxiesJob?.cancel()
        routingModeJob?.cancel()
        delayedUpdateCheckJob?.cancel()
        autoUpdateJob?.cancel()
        autoTestSummaryJob?.cancel()
        flushPendingRulesReloadNow()
        proxySelectJobs.values.forEach { it.cancel() }
        proxySelectJobs.clear()
        cancelAllDelayTests()
        proxyDelayRunner.close()
        if (settingsCoalescerLazy.isInitialized()) {
            settingsCoalescer.flushPendingReloadNow()
        }
        VpnIpcClient.unbind(getApplication())
        clearPendingBackup()
        tvServer?.stop()
        tvServer = null
        updateActionsChannel.close()
        super.onCleared()
    }
}
