package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DarkMode
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.core.ProfileAutoTestSummary
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.TunEngine
import com.qzyrium.vpn.data.TunStack
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnDiagnosticsSnapshot
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.MascotPose
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.TourMascot
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.vpn.HevTunBridge
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

@Immutable
private data class SettingsUiSlice(
    val settings: AppSettings,
    val customThemes: List<CustomThemePack>,
    val activeProfile: ProfileItem?,
    val geoFileSizes: Map<GeoDatabaseKind, Long>,
    val geoUpdatingKinds: Set<GeoDatabaseKind>,
    val coreVersion: String,
    val mihomoVersion: String?,
    val checkingAppUpdate: Boolean,
    val downloadingAppUpdate: Boolean,
    val appUpdateDownloadProgress: Int?,
    val appUpdateVersion: String?,
    val appUpdateUrl: String?,
    val appUpdateNotes: String?,
    val hasInstalledApps: Boolean,
    val backgroundLoading: Boolean,
    val vpnDiagnostics: VpnDiagnosticsSnapshot,
    val manualDelayProbeCount: Long,
    val autoTestSummary: ProfileAutoTestSummary,
    val tourOpen: Boolean,
    val tourStep: Int,
)

/**
 * Settings Hub ported 1-to-1 from Desktop `crates/qzyrium-gpui/src/pages/settings.rs`:
 * - Connection Modes card (`TUN` vs `Proxy`)
 * - Interface group with exact Desktop `settings_select` dropdowns for Language & Theme
 *   + collapsible `Пользовательские темы` (`pack_manager`) with Download Example, Upload JSON, and list.
 * - Network, DNS & Sniffer, Mihomo Core Ports, Geodata & Backup, Split Tunneling.
 */
@Composable
fun SettingsScreen(
    state: QzyriumUiState,
    onSetLanguage: (String) -> Unit,
    onSelectThemeId: (String) -> Unit,
    onSetSeasonalThemes: (Boolean) -> Unit,
    onSetUseDynamicTheme: (Boolean) -> Unit,
    onSelectAppIcon: (String) -> Unit,
    onImportThemeJson: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onDeleteCustomTheme: (String) -> Unit,
    onPickBackgroundImage: () -> Unit,
    onClearBackgroundImage: () -> Unit,
    onSetBackgroundEnabled: (Boolean) -> Unit,
    onSetGlobeTwinkle: (Boolean) -> Unit,
    onSetBackgroundBlur: (Int, Boolean) -> Unit,
    onClearLiveBackgroundBlur: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onSetTunEngine: (TunEngine) -> Unit,
    onSetTunStack: (TunStack) -> Unit,
    onSetIpv6: (Boolean) -> Unit,
    onSetAllowLan: (Boolean) -> Unit,
    onSetAutoConnectBoot: (Boolean) -> Unit,
    onSetAutoUpdateProfiles: (Boolean) -> Unit,
    onSetTvOverscan: (Boolean) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onApplySplitPackages: (Set<String>) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onSetDnsOverride: (Boolean) -> Unit,
    onSetDnsFakeIp: (Boolean) -> Unit,
    onSetSnifferOverride: (Boolean) -> Unit,
    onSetSnifferEnabled: (Boolean) -> Unit,
    onSetLogLevel: (String) -> Unit,
    onSetUriImportAutoGroup: (Boolean) -> Unit,
    onSetAutoTestIntervalSec: (Int) -> Unit,
    onSetAutoTestMaxNodes: (Int) -> Unit,
    onBuildActiveConfigPreview: suspend () -> Result<String>,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String, delayTimeoutMs: Int) -> Boolean,
    onSaveGeoDownloadMirror: (String) -> Boolean,
    onUpdateGeoDatabase: (GeoDatabaseKind) -> Unit,
    onExportBackup: (String) -> Unit,
    onImportBackup: (String) -> Unit,
    onCheckAppUpdate: () -> Unit,
    onDownloadAppUpdate: () -> Unit,
    onRestartTour: () -> Unit,
) {
    var showAppPicker by remember { mutableStateOf(false) }

    // Isolate SettingsScreenContent from 1-second VPN traffic/connection/log ticks in QzyriumUiState.
    val activeProfile = state.activeProfile
    val hasInstalledApps = state.installedApps.isNotEmpty()
    val slice = remember(
        state.settings,
        state.customThemes,
        activeProfile,
        state.geoFileSizes,
        state.geoUpdatingKinds,
        state.coreVersion,
        state.mihomoVersion,
        state.checkingAppUpdate,
        state.downloadingAppUpdate,
        state.appUpdateDownloadProgress,
        state.appUpdateVersion,
        state.appUpdateUrl,
        state.appUpdateNotes,
        hasInstalledApps,
        state.backgroundLoading,
        state.vpn.diagnostics,
        state.manualDelayProbeCount,
        state.autoTestSummary,
        state.tourOpen,
        state.tourStep,
    ) {
        SettingsUiSlice(
            settings = state.settings,
            customThemes = state.customThemes,
            activeProfile = activeProfile,
            geoFileSizes = state.geoFileSizes,
            geoUpdatingKinds = state.geoUpdatingKinds,
            coreVersion = state.coreVersion,
            mihomoVersion = state.mihomoVersion,
            checkingAppUpdate = state.checkingAppUpdate,
            downloadingAppUpdate = state.downloadingAppUpdate,
            appUpdateDownloadProgress = state.appUpdateDownloadProgress,
            appUpdateVersion = state.appUpdateVersion,
            appUpdateUrl = state.appUpdateUrl,
            appUpdateNotes = state.appUpdateNotes,
            hasInstalledApps = hasInstalledApps,
            backgroundLoading = state.backgroundLoading,
            vpnDiagnostics = state.vpn.diagnostics,
            manualDelayProbeCount = state.manualDelayProbeCount,
            autoTestSummary = state.autoTestSummary,
            tourOpen = state.tourOpen,
            tourStep = state.tourStep,
        )
    }

    SettingsScreenContent(
        slice = slice,
        onSetLanguage = onSetLanguage,
        onSelectThemeId = onSelectThemeId,
        onSetSeasonalThemes = onSetSeasonalThemes,
        onSetUseDynamicTheme = onSetUseDynamicTheme,
        onSelectAppIcon = onSelectAppIcon,
        onImportThemeJson = onImportThemeJson,
        onImportThemeFile = onImportThemeFile,
        onExportThemeTemplate = onExportThemeTemplate,
        onDeleteCustomTheme = onDeleteCustomTheme,
        onPickBackgroundImage = onPickBackgroundImage,
        onClearBackgroundImage = onClearBackgroundImage,
        onSetBackgroundEnabled = onSetBackgroundEnabled,
        onSetGlobeTwinkle = onSetGlobeTwinkle,
        onSetBackgroundBlur = onSetBackgroundBlur,
        onClearLiveBackgroundBlur = onClearLiveBackgroundBlur,
        onSetTun = onSetTun,
        onSetTunEngine = onSetTunEngine,
        onSetTunStack = onSetTunStack,
        onSetIpv6 = onSetIpv6,
        onSetAllowLan = onSetAllowLan,
        onSetAutoConnectBoot = onSetAutoConnectBoot,
        onSetAutoUpdateProfiles = onSetAutoUpdateProfiles,
        onSetTvOverscan = onSetTvOverscan,
        onSetSplitMode = onSetSplitMode,
        onLoadInstalledApps = onLoadInstalledApps,
        onSetDnsOverride = onSetDnsOverride,
        onSetDnsFakeIp = onSetDnsFakeIp,
        onSetSnifferOverride = onSetSnifferOverride,
        onSetSnifferEnabled = onSetSnifferEnabled,
        onSetLogLevel = onSetLogLevel,
        onSetUriImportAutoGroup = onSetUriImportAutoGroup,
        onSetAutoTestIntervalSec = onSetAutoTestIntervalSec,
        onSetAutoTestMaxNodes = onSetAutoTestMaxNodes,
        onBuildActiveConfigPreview = onBuildActiveConfigPreview,
        onSaveNetworkPorts = onSaveNetworkPorts,
        onSaveGeoDownloadMirror = onSaveGeoDownloadMirror,
        onUpdateGeoDatabase = onUpdateGeoDatabase,
        onExportBackup = onExportBackup,
        onImportBackup = onImportBackup,
        onCheckAppUpdate = onCheckAppUpdate,
        onDownloadAppUpdate = onDownloadAppUpdate,
        onRestartTour = onRestartTour,
        onOpenAppPicker = { showAppPicker = true },
    )

    if (showAppPicker && state.settings.splitTunnelMode != SplitTunnelMode.DISABLED) {
        SplitTunnelAppsDialog(
            splitMode = state.settings.splitTunnelMode,
            selectedPackages = state.settings.splitTunnelPackages,
            installedApps = state.installedApps,
            loadingInstalledApps = state.loadingInstalledApps,
            onApplyPackages = onApplySplitPackages,
            onReloadApps = onLoadInstalledApps,
            onDismiss = { showAppPicker = false },
        )
    }
}

@Composable
private fun SettingsScreenContent(
    slice: SettingsUiSlice,
    onSetLanguage: (String) -> Unit,
    onSelectThemeId: (String) -> Unit,
    onSetSeasonalThemes: (Boolean) -> Unit,
    onSetUseDynamicTheme: (Boolean) -> Unit,
    onSelectAppIcon: (String) -> Unit,
    onImportThemeJson: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onDeleteCustomTheme: (String) -> Unit,
    onPickBackgroundImage: () -> Unit,
    onClearBackgroundImage: () -> Unit,
    onSetBackgroundEnabled: (Boolean) -> Unit,
    onSetGlobeTwinkle: (Boolean) -> Unit,
    onSetBackgroundBlur: (Int, Boolean) -> Unit,
    onClearLiveBackgroundBlur: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onSetTunEngine: (TunEngine) -> Unit,
    onSetTunStack: (TunStack) -> Unit,
    onSetIpv6: (Boolean) -> Unit,
    onSetAllowLan: (Boolean) -> Unit,
    onSetAutoConnectBoot: (Boolean) -> Unit,
    onSetAutoUpdateProfiles: (Boolean) -> Unit,
    onSetTvOverscan: (Boolean) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onSetDnsOverride: (Boolean) -> Unit,
    onSetDnsFakeIp: (Boolean) -> Unit,
    onSetSnifferOverride: (Boolean) -> Unit,
    onSetSnifferEnabled: (Boolean) -> Unit,
    onSetLogLevel: (String) -> Unit,
    onSetUriImportAutoGroup: (Boolean) -> Unit,
    onSetAutoTestIntervalSec: (Int) -> Unit,
    onSetAutoTestMaxNodes: (Int) -> Unit,
    onBuildActiveConfigPreview: suspend () -> Result<String>,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String, delayTimeoutMs: Int) -> Boolean,
    onSaveGeoDownloadMirror: (String) -> Boolean,
    onUpdateGeoDatabase: (GeoDatabaseKind) -> Unit,
    onExportBackup: (String) -> Unit,
    onImportBackup: (String) -> Unit,
    onCheckAppUpdate: () -> Unit,
    onDownloadAppUpdate: () -> Unit,
    onRestartTour: () -> Unit,
    onOpenAppPicker: () -> Unit,
) {
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val s = slice.settings
    val hevAvailable = remember { HevTunBridge.isLibraryAvailable() }
    val listState = rememberLazyListState()

    var customThemesExpanded by remember { mutableStateOf(false) }
    var networkExpanded by remember { mutableStateOf(false) }
    var dnsSnifferExpanded by remember { mutableStateOf(false) }
    var corePortsExpanded by remember { mutableStateOf(false) }
    var resourcesExpanded by remember { mutableStateOf(false) }

    LaunchedEffect(slice.tourOpen, slice.tourStep) {
        if (!slice.tourOpen) return@LaunchedEffect
        when (slice.tourStep) {
            4 -> {
                networkExpanded = true
                listState.animateScrollToItem(5)
            }
            8 -> {
                listState.animateScrollToItem(9)
            }
        }
    }
    var showPasteThemeDialog by remember { mutableStateOf(false) }
    var showTvPortsDialog by remember { mutableStateOf(false) }
    var showTvGeoMirrorDialog by remember { mutableStateOf(false) }
    var showWhatsNewDialog by remember { mutableStateOf(false) }
    var showConfigPreviewDialog by remember { mutableStateOf(false) }
    var pasteThemeJson by remember { mutableStateOf("") }
    var mixedPortText by remember(s.mixedPort) { mutableStateOf(s.mixedPort.toString()) }
    var ctrlPortText by remember(s.controllerPort) { mutableStateOf(s.controllerPort.toString()) }
    var delayUrlText by remember(s.delayTestUrl) { mutableStateOf(s.delayTestUrl) }
    var delayTimeoutText by remember(s.delayTestTimeoutMs) { mutableStateOf(s.delayTestTimeoutMs.toString()) }
    var uaText by remember(s.userAgent) { mutableStateOf(s.userAgent) }
    var geoMirrorText by remember(s.geoDownloadMirror) { mutableStateOf(s.geoDownloadMirror) }

    val languageOptions = remember {
        listOf("ru" to "Русский", "en" to "English")
    }

    val darkLbl = resStr(R.string.settings_dark)
    val lightLbl = resStr(R.string.settings_light)
    val systemLbl = resStr(R.string.settings_system)
    val builtInGroupLbl = resStr(R.string.settings_built_in)
    val darkGroupLbl = resStr(R.string.settings_dark_2)
    val lightGroupLbl = resStr(R.string.settings_light_2)
    val themeOptionGroups = remember(
        slice.customThemes,
        darkLbl,
        lightLbl,
        systemLbl,
        builtInGroupLbl,
        darkGroupLbl,
        lightGroupLbl,
    ) {
        buildList {
            add(
                SelectOptionGroup(
                    header = builtInGroupLbl,
                    options = listOf(
                        SelectOptionItem("dark", darkLbl, Icons.Rounded.DarkMode),
                        SelectOptionItem("light", lightLbl, Icons.Rounded.LightMode),
                        SelectOptionItem("system", systemLbl, Icons.Rounded.Devices),
                    ),
                ),
            )
            val customDark = slice.customThemes
                .filter { !it.mode.equals("light", ignoreCase = true) }
                .map { SelectOptionItem(it.id, it.name, Icons.Rounded.DarkMode) }
            if (customDark.isNotEmpty()) {
                add(SelectOptionGroup(header = darkGroupLbl, options = customDark))
            }
            val customLight = slice.customThemes
                .filter { it.mode.equals("light", ignoreCase = true) }
                .map { SelectOptionItem(it.id, it.name, Icons.Rounded.LightMode) }
            if (customLight.isNotEmpty()) {
                add(SelectOptionGroup(header = lightGroupLbl, options = customLight))
            }
        }
    }

    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = if (isTv) 24.dp else 14.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        item(key = "settings-title", contentType = "settings-title") {
            SectionTitle(title = resStr(R.string.settings_settings))
        }

        // 0. App Version Banner (clean for everyday users; technical core details live in the collapsible Core group below)
        item(key = "settings-version", contentType = "settings-version") {
            AppVersionBannerCard(
                appVersion = BuildConfig.VERSION_NAME,
                checking = slice.checkingAppUpdate,
                downloading = slice.downloadingAppUpdate,
                downloadProgress = slice.appUpdateDownloadProgress,
                updateVersion = slice.appUpdateVersion,
                updateUrl = slice.appUpdateUrl,
                onOpenWhatsNew = { showWhatsNewDialog = true },
                onCheckUpdate = onCheckAppUpdate,
                onDownloadUpdate = onDownloadAppUpdate,
            )
        }

        // 1. Interface Card (always expanded like Desktop `interface` group)
        item(key = "settings-interface", contentType = "settings-interface") {
            SettingsInterfaceCard(
                settings = s,
                customThemes = slice.customThemes,
                isTv = isTv,
                customThemesExpanded = customThemesExpanded,
                onToggleCustomThemesExpanded = { customThemesExpanded = !customThemesExpanded },
                languageOptions = languageOptions,
                themeOptionGroups = themeOptionGroups,
                onSetLanguage = onSetLanguage,
                onSelectThemeId = onSelectThemeId,
                onSetSeasonalThemes = onSetSeasonalThemes,
                onSetUseDynamicTheme = onSetUseDynamicTheme,
                onSelectAppIcon = onSelectAppIcon,
                onImportThemeFile = onImportThemeFile,
                onExportThemeTemplate = onExportThemeTemplate,
                onOpenPasteThemeDialog = { showPasteThemeDialog = true },
                onDeleteCustomTheme = onDeleteCustomTheme,
                backgroundLoading = slice.backgroundLoading,
                hasProfileBackground = !slice.activeProfile?.background.isNullOrBlank(),
                onPickBackgroundImage = onPickBackgroundImage,
                onClearBackgroundImage = onClearBackgroundImage,
                onSetBackgroundEnabled = onSetBackgroundEnabled,
                onSetGlobeTwinkle = onSetGlobeTwinkle,
                onSetBackgroundBlur = onSetBackgroundBlur,
                onClearLiveBackgroundBlur = onClearLiveBackgroundBlur,
            )
        }

        // 2. Startup Card (always expanded like Desktop `startup` group)
        item(key = "settings-startup", contentType = "settings-startup") {
            SettingsStartupCard(
                settings = s,
                isTv = isTv,
                onSetAutoConnectBoot = onSetAutoConnectBoot,
                onSetAutoUpdateProfiles = onSetAutoUpdateProfiles,
                onSetTvOverscan = onSetTvOverscan,
            )
        }

        // 3. Split Tunneling (everyday user feature)
        item(key = "settings-split-tunnel", contentType = "settings-split-tunnel") {
            SettingsSplitTunnelCard(
                settings = s,
                onSetSplitMode = onSetSplitMode,
                onOpenAppPicker = {
                    if (!slice.hasInstalledApps) {
                        onLoadInstalledApps()
                    }
                    onOpenAppPicker()
                },
            )
        }

        // --- Collapsible Technical Groups (collapsed by default like Desktop `settings.rs`) ---

        // 4. Collapsible: Connection Mode & Network
        item(key = "settings-network-collapsible", contentType = "settings-network") {
            Box(modifier = Modifier.tourTarget("capture")) {
                SettingsNetworkCard(
                    settings = s,
                    expanded = networkExpanded,
                    onToggleExpanded = { networkExpanded = !networkExpanded },
                    onSetTun = onSetTun,
                    onSetIpv6 = onSetIpv6,
                    onSetAllowLan = onSetAllowLan,
                )
            }
        }

        // 5. Collapsible: DNS & Sniffer
        item(key = "settings-dns-sniffer", contentType = "settings-dns-sniffer") {
            SettingsDnsSnifferCard(
                settings = s,
                expanded = dnsSnifferExpanded,
                onToggleExpanded = { dnsSnifferExpanded = !dnsSnifferExpanded },
                onSetDnsOverride = onSetDnsOverride,
                onSetDnsFakeIp = onSetDnsFakeIp,
                onSetSnifferOverride = onSetSnifferOverride,
                onSetSnifferEnabled = onSetSnifferEnabled,
            )
        }

        // 6. Collapsible: Mihomo Core Info, Ports & Latency Test
        item(key = "settings-ports", contentType = "settings-ports") {
            SettingsMihomoCoreCard(
                settings = s,
                coreVersion = slice.coreVersion,
                mihomoVersion = slice.mihomoVersion,
                hevAvailable = hevAvailable,
                vpnDiagnostics = slice.vpnDiagnostics,
                manualDelayProbeCount = slice.manualDelayProbeCount,
                autoTestSummary = slice.autoTestSummary,
                isTv = isTv,
                expanded = corePortsExpanded,
                onToggleExpanded = { corePortsExpanded = !corePortsExpanded },
                mixedPortText = mixedPortText,
                ctrlPortText = ctrlPortText,
                delayUrlText = delayUrlText,
                delayTimeoutText = delayTimeoutText,
                uaText = uaText,
                onMixedPortTextChange = { mixedPortText = it },
                onCtrlPortTextChange = { ctrlPortText = it },
                onDelayUrlTextChange = { delayUrlText = it },
                onDelayTimeoutTextChange = { delayTimeoutText = it },
                onUaTextChange = { uaText = it },
                onSetLogLevel = onSetLogLevel,
                onSetUriImportAutoGroup = onSetUriImportAutoGroup,
                onSetAutoTestIntervalSec = onSetAutoTestIntervalSec,
                onSetAutoTestMaxNodes = onSetAutoTestMaxNodes,
                onSetTunEngine = onSetTunEngine,
                onSetTunStack = onSetTunStack,
                onOpenConfigPreview = { showConfigPreviewDialog = true },
                onOpenTvPortsDialog = {
                    mixedPortText = s.mixedPort.toString()
                    ctrlPortText = s.controllerPort.toString()
                    delayUrlText = s.delayTestUrl
                    delayTimeoutText = s.delayTestTimeoutMs.toString()
                    uaText = s.userAgent
                    showTvPortsDialog = true
                },
                onSaveNetworkPorts = onSaveNetworkPorts,
            )
        }

        // 7. Collapsible: Resources (GeoIP / GeoSite) & Backup
        item(key = "settings-resources", contentType = "settings-resources") {
            SettingsResourcesBackupCard(
                geoDownloadMirror = s.geoDownloadMirror,
                geoMirrorText = geoMirrorText,
                onGeoMirrorTextChange = { geoMirrorText = it },
                onSaveGeoMirror = onSaveGeoDownloadMirror,
                onOpenTvGeoMirrorDialog = {
                    geoMirrorText = s.geoDownloadMirror
                    showTvGeoMirrorDialog = true
                },
                geoFileSizes = slice.geoFileSizes,
                geoUpdatingKinds = slice.geoUpdatingKinds,
                isTv = isTv,
                expanded = resourcesExpanded,
                onToggleExpanded = { resourcesExpanded = !resourcesExpanded },
                onUpdateGeoDatabase = onUpdateGeoDatabase,
                onExportBackup = onExportBackup,
                onImportBackup = onImportBackup,
            )
        }

        // 8. Interactive Tour Mascot Card (matching Desktop `hub_overview.rs::render_tour_mascot_card`)
        item(key = "settings-tour-card", contentType = "settings-tour-card") {
            SettingsTourMascotCard(
                onRestartTour = onRestartTour,
                modifier = Modifier.tourTarget("restart-tour"),
            )
        }
    }

    if (showTvPortsDialog) {
        TvPortsEditDialog(
            settings = s,
            mixedPortText = mixedPortText,
            ctrlPortText = ctrlPortText,
            delayUrlText = delayUrlText,
            delayTimeoutText = delayTimeoutText,
            uaText = uaText,
            onMixedPortTextChange = { mixedPortText = it },
            onCtrlPortTextChange = { ctrlPortText = it },
            onDelayUrlTextChange = { delayUrlText = it },
            onDelayTimeoutTextChange = { delayTimeoutText = it },
            onUaTextChange = { uaText = it },
            onSaveNetworkPorts = onSaveNetworkPorts,
            onDismiss = { showTvPortsDialog = false },
        )
    }

    if (showTvGeoMirrorDialog) {
        TvGeoMirrorDialog(
            currentMirror = s.geoDownloadMirror,
            geoMirrorText = geoMirrorText,
            onGeoMirrorTextChange = { geoMirrorText = it },
            onSaveGeoMirror = onSaveGeoDownloadMirror,
            onDismiss = { showTvGeoMirrorDialog = false },
        )
    }

    if (showPasteThemeDialog) {
        PasteThemeJsonDialog(
            pasteThemeJson = pasteThemeJson,
            onPasteThemeJsonChange = { pasteThemeJson = it },
            onImportThemeJson = onImportThemeJson,
            onDismiss = { showPasteThemeDialog = false },
        )
    }

    if (showWhatsNewDialog) {
        WhatsNewDialog(
            updateVersion = slice.appUpdateVersion,
            updateNotes = slice.appUpdateNotes,
            onDismiss = { showWhatsNewDialog = false },
        )
    }

    if (showConfigPreviewDialog) {
        RenderedConfigPreviewDialog(
            onLoadConfig = onBuildActiveConfigPreview,
            onDismiss = { showConfigPreviewDialog = false },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SettingsTourMascotCard(
    onRestartTour: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(modifier = modifier.fillMaxWidth()) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                TourMascot(
                    pose = MascotPose.SMIRK,
                    mascotName = resStr(R.string.tour_mascot_name),
                    height = 68.dp,
                )
                Column(
                    modifier = Modifier.weight(1f, fill = false),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = resStr(R.string.tour_settings_title),
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                    )
                    Text(
                        text = resStr(R.string.tour_settings_description),
                        fontSize = 13.sp,
                        lineHeight = 18.sp,
                        color = c.mutedForeground,
                    )
                }
            }
            QzyriumFocusableChip(
                label = resStr(R.string.tour_restart),
                active = false,
                onClick = onRestartTour,
                modifier = Modifier.align(Alignment.CenterVertically),
            )
        }
    }
}
