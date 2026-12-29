package com.qzyrium.vpn.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.components.DesktopRoutingToggle
import com.qzyrium.vpn.ui.components.BackgroundCropDialog
import com.qzyrium.vpn.ui.components.LocalTourOpen
import com.qzyrium.vpn.ui.components.LocalTourTargetRegistry
import com.qzyrium.vpn.ui.components.MascotTourOverlay
import com.qzyrium.vpn.ui.components.PageBackgroundLayer
import com.qzyrium.vpn.ui.components.SeasonalGreetingBanner
import com.qzyrium.vpn.ui.components.SeasonalOverlay
import com.qzyrium.vpn.ui.components.TourTargetRegistry
import com.qzyrium.vpn.ui.components.tourTarget
import kotlinx.coroutines.flow.StateFlow
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.VpnStatusDot
import com.qzyrium.vpn.ui.screens.ConnectionsScreen
import com.qzyrium.vpn.ui.screens.DashboardScreen
import com.qzyrium.vpn.ui.screens.LogsScreen
import com.qzyrium.vpn.ui.screens.ProfilesScreen
import com.qzyrium.vpn.ui.screens.ProxiesScreen
import com.qzyrium.vpn.ui.screens.RulesScreen
import com.qzyrium.vpn.ui.screens.SettingsScreen
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.ScienceGothicFontFamily
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.dividerColor
import com.qzyrium.vpn.ui.theme.phoneBottomBarBg
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.ui.theme.resStr

internal data class NavItemSpec(
    val dest: NavDestination,
    @StringRes val labelRes: Int,
    @DrawableRes val iconRes: Int,
)

// Exact Desktop sidebar workspace group & Tabler icons (`crates/qzyrium-gpui/src/components/sidebar.rs`)
internal val DESKTOP_WORKSPACE_ITEMS = listOf(
    NavItemSpec(NavDestination.DASHBOARD, R.string.nav_overview, R.drawable.ic_tabler_home),
    NavItemSpec(NavDestination.PROXIES, R.string.nav_proxies, R.drawable.ic_tabler_server_2),
    NavItemSpec(NavDestination.PROFILES, R.string.nav_profiles, R.drawable.ic_tabler_files),
    NavItemSpec(NavDestination.CONNECTIONS, R.string.nav_connections, R.drawable.ic_tabler_plug_connected),
    NavItemSpec(NavDestination.RULES, R.string.nav_rules, R.drawable.ic_tabler_route),
    NavItemSpec(NavDestination.LOGS, R.string.nav_logs, R.drawable.ic_tabler_list_details),
)

internal val SETTINGS_ITEM = NavItemSpec(
    NavDestination.SETTINGS,
    R.string.nav_settings,
    R.drawable.ic_tabler_settings,
)

private val PHONE_BOTTOM_ITEMS = listOf(
    NavItemSpec(NavDestination.DASHBOARD, R.string.nav_overview, R.drawable.ic_tabler_home),
    NavItemSpec(NavDestination.PROXIES, R.string.nav_proxies, R.drawable.ic_tabler_server_2),
    NavItemSpec(NavDestination.PROFILES, R.string.nav_profiles, R.drawable.ic_tabler_files),
    NavItemSpec(NavDestination.RULES, R.string.nav_network, R.drawable.ic_tabler_plug_connected),
    NavItemSpec(NavDestination.SETTINGS, R.string.nav_settings, R.drawable.ic_tabler_settings),
)

@Composable
internal fun AdaptiveQzyriumShell(
    state: QzyriumUiState,
    viewModel: QzyriumViewModel,
    onToggleVpn: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onExportBackup: (String) -> Unit,
    onImportBackup: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onPickBackgroundImage: () -> Unit,
    onDownloadAppUpdate: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val snackbarHostState = remember { SnackbarHostState() }
    val sidebarFocus = remember { FocusRequester() }
    var sidebarHasFocus by remember { mutableStateOf(false) }

    BackHandler(enabled = deviceClass == UiDeviceClass.TV && (!sidebarHasFocus || state.activeDestination != NavDestination.DASHBOARD)) {
        if (!sidebarHasFocus) {
            runCatching { sidebarFocus.requestFocus() }
        } else if (state.activeDestination != NavDestination.DASHBOARD) {
            viewModel.selectDestination(NavDestination.DASHBOARD)
        }
    }
    BackHandler(enabled = deviceClass != UiDeviceClass.TV && state.activeDestination != NavDestination.DASHBOARD) {
        viewModel.selectDestination(NavDestination.DASHBOARD)
    }

    LaunchedEffect(state.toastMessage) {
        val msg = state.toastMessage
        if (!msg.isNullOrBlank()) {
            snackbarHostState.showSnackbar(msg)
            viewModel.clearToast(msg)
        }
    }

    val isWide = deviceClass != UiDeviceClass.PHONE
    val snackbarPaddingMod = if (deviceClass == UiDeviceClass.TV && state.settings.tvOverscanPadding) {
        Modifier.padding(horizontal = 28.dp, vertical = 16.dp)
    } else {
        Modifier
    }
    val tourRegistry = remember { TourTargetRegistry() }

    CompositionLocalProvider(
        LocalTourTargetRegistry provides tourRegistry,
        LocalTourOpen provides state.tourOpen,
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Scaffold(
                containerColor = c.background,
                snackbarHost = { SnackbarHost(snackbarHostState, modifier = snackbarPaddingMod) },
        topBar = {
            if (!isWide) {
                PhoneDesktopTopBar(
                    vpnState = state.vpn.state,
                    enableTun = state.settings.enableTun,
                    mode = state.settings.mode,
                    updateVersion = state.appUpdateVersion,
                    onSelectMode = viewModel::setRoutingMode,
                    onOpenUpdate = { viewModel.selectDestination(NavDestination.SETTINGS) },
                )
            }
        },
        bottomBar = {
            if (!isWide) {
                PhoneDesktopBottomBar(
                    active = state.activeDestination,
                    hasAppUpdate = !state.appUpdateVersion.isNullOrBlank(),
                    onSelect = viewModel::selectDestination,
                )
            }
        },
    ) { innerPadding ->
        val bgSource = state.settings.customBackgroundPath?.takeIf { it.isNotBlank() }
            ?: state.activeProfile?.background?.takeIf { it.isNotBlank() }
        val bgProxyPort = if (state.vpn.state == VpnConnectionState.CONNECTED) {
            state.settings.mixedPort
        } else {
            null
        }
        val destinationContent: @Composable () -> Unit = {
            QzyriumDestinationContent(
                destination = state.activeDestination,
                state = state,
                viewModel = viewModel,
                onToggleVpn = onToggleVpn,
                onSetTun = onSetTun,
                onExportBackup = onExportBackup,
                onImportBackup = onImportBackup,
                onImportThemeFile = onImportThemeFile,
                onExportThemeTemplate = onExportThemeTemplate,
                onPickBackgroundImage = onPickBackgroundImage,
                onDownloadAppUpdate = onDownloadAppUpdate,
            )
        }
        val contentBody: @Composable (Modifier) -> Unit = { contentMod ->
            Box(modifier = contentMod) {
                IsolatedLivePageBackgroundLayer(
                    source = bgSource,
                    enabled = state.settings.backgroundEnabled,
                    persistedBlurPx = state.settings.backgroundBlur,
                    liveBlurFlow = viewModel.liveBackgroundBlur,
                    proxyPort = bgProxyPort,
                )
                SeasonalOverlay(effect = c.seasonalEffect)
                val isPhoneNetworkGroup = !isWide && (
                    state.activeDestination == NavDestination.RULES ||
                        state.activeDestination == NavDestination.CONNECTIONS ||
                        state.activeDestination == NavDestination.LOGS
                    )
                if (isPhoneNetworkGroup) {
                    Column(modifier = Modifier.fillMaxSize()) {
                        // Clean native underline tab bar (replaces 3 bordered boxes)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(c.sidebar)
                                .padding(horizontal = 6.dp),
                        ) {
                            val phoneSubTabs = remember {
                                listOf(
                                    NavDestination.RULES to R.string.nav_rules,
                                    NavDestination.CONNECTIONS to R.string.nav_connections,
                                    NavDestination.LOGS to R.string.nav_logs,
                                )
                            }
                            phoneSubTabs.forEach { (dest, labelRes) ->
                                val activeSub = state.activeDestination == dest
                                Column(
                                    modifier = Modifier
                                        .weight(1f)
                                        .clickable { viewModel.selectDestination(dest) }
                                        .padding(top = 10.dp, start = 2.dp, end = 2.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Text(
                                        text = resStr(labelRes),
                                        fontSize = 14.sp,
                                        fontWeight = if (activeSub) FontWeight.SemiBold else FontWeight.Medium,
                                        color = if (activeSub) c.foreground else c.mutedForeground,
                                        maxLines = 1,
                                        softWrap = false,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Spacer(Modifier.height(8.dp))
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth(0.55f)
                                            .height(2.dp)
                                            .clip(RoundedCornerShape(99.dp))
                                            .background(if (activeSub) c.primary else Color.Transparent),
                                    )
                                }
                            }
                        }
                        HorizontalDivider(thickness = 0.5.dp, color = dividerColor(c))
                        Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                            destinationContent()
                        }
                    }
                } else {
                    destinationContent()
                }
                if (!isWide && state.activeDestination != NavDestination.DASHBOARD) {
                    val bottomFadeColor = phoneBottomBarBg(c).copy(alpha = if (c.isDark) 0.72f else 0.55f)
                    Box(
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .height(18.dp)
                            .background(
                                Brush.verticalGradient(
                                    colors = listOf(Color.Transparent, bottomFadeColor),
                                ),
                            ),
                    )
                }
                SeasonalGreetingBanner(
                    themeId = c.id,
                    dismissedKeys = state.settings.dismissedSeasonalGreetings,
                    isRussian = state.settings.language.startsWith("ru", ignoreCase = true),
                    onDismiss = viewModel::dismissSeasonalGreeting,
                    suppressed = state.tourOpen,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(horizontal = 14.dp, vertical = 14.dp),
                )
            }
        }

        when (deviceClass) {
            UiDeviceClass.TV -> {
                TvOverlayNavigationShell(
                    state = state,
                    sidebarHasFocus = sidebarHasFocus,
                    sidebarFocusRequester = sidebarFocus,
                    onFocusStateChange = { sidebarHasFocus = it },
                    onSelect = viewModel::selectDestination,
                    onSelectMode = viewModel::setRoutingMode,
                    contentBody = contentBody,
                )
            }
            UiDeviceClass.TABLET -> {
                val sidebarInsets = WindowInsets.systemBars
                    .union(WindowInsets.displayCutout)
                    .only(WindowInsetsSides.Vertical + WindowInsetsSides.Start)
                val contentInsets = WindowInsets.safeDrawing
                    .only(WindowInsetsSides.Vertical + WindowInsetsSides.End)
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(c.background),
                ) {
                    DesktopSidebar(
                        active = state.activeDestination,
                        vpnState = state.vpn.state,
                        enableTun = state.settings.enableTun,
                        mode = state.settings.mode,
                        updateVersion = state.appUpdateVersion,
                        collapsibleTvRail = false,
                        sidebarHasFocus = false,
                        extraStartPadding = 0.dp,
                        extraTopPadding = 0.dp,
                        extraBottomPadding = 0.dp,
                        sidebarFocusRequester = sidebarFocus,
                        onFocusStateChange = { sidebarHasFocus = it },
                        onSelect = viewModel::selectDestination,
                        onSelectMode = viewModel::setRoutingMode,
                        modifier = Modifier
                            .background(c.sidebar)
                            .windowInsetsPadding(sidebarInsets),
                    )
                    VerticalDivider(thickness = 1.dp, color = dividerColor(c))
                    contentBody(
                        Modifier
                            .weight(1f)
                            .fillMaxHeight()
                            .windowInsetsPadding(contentInsets),
                    )
                }
            }
            UiDeviceClass.PHONE -> {
                contentBody(
                    Modifier
                        .fillMaxSize()
                        .background(c.background)
                        .padding(innerPadding)
                        .consumeWindowInsets(innerPadding)
                        .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal))
                        .imePadding(),
                )
            }
        }
            }

            MascotTourOverlay(
                tourOpen = state.tourOpen,
                tourStep = state.tourStep,
                registry = tourRegistry,
                tvOverscanPadding = state.settings.tvOverscanPadding,
                onNext = viewModel::nextTourStep,
                onPrev = viewModel::prevTourStep,
                onClose = viewModel::closeTour,
            )
        }
    }

    state.pendingBackgroundCrop?.let { prepared ->
        BackgroundCropDialog(
            prepared = prepared,
            onApply = viewModel::applyCustomBackgroundCrop,
            onDismiss = viewModel::cancelCustomBackgroundCrop,
        )
    }
}

@Composable
internal fun QzyriumDestinationContent(
    destination: NavDestination,
    state: QzyriumUiState,
    viewModel: QzyriumViewModel,
    onToggleVpn: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onExportBackup: (String) -> Unit,
    onImportBackup: (String) -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
    onPickBackgroundImage: () -> Unit,
    onDownloadAppUpdate: () -> Unit,
) {
    val onOpenTvImport = remember(viewModel) {
        {
            viewModel.selectDestination(NavDestination.PROFILES)
            viewModel.startTvWebImport()
        }
    }
    val onOpenServiceCheck = remember(viewModel) { { viewModel.openAndRunServiceCheck() } }
    val onNotifyCopied = remember(viewModel) { { msg: String -> viewModel.showToast(msg) } }
    when (destination) {
        NavDestination.DASHBOARD -> DashboardScreen(
            state = state,
            globeLocationsFlow = viewModel.globeLocations,
            onToggleVpn = onToggleVpn,
            onSelectMode = viewModel::setRoutingMode,
            onNavigate = viewModel::selectDestination,
            onSetSheetCollapsed = viewModel::setDashboardSheetCollapsed,
            onOpenTvImport = onOpenTvImport,
            onGlobeVisibilityChanged = viewModel::setDashboardGlobeVisible,
        )
        NavDestination.PROXIES -> ProxiesScreen(
            state = state,
            onSelectNode = viewModel::selectProxyNode,
            onClearFixed = viewModel::clearFixedProxy,
            onTestGroupDelays = viewModel::testGroupDelays,
            onTestAllDelays = viewModel::testAllGroupsDelays,
            onOpenServiceCheck = onOpenServiceCheck,
            onSelectServiceCheckTab = viewModel::selectServiceCheckTab,
            onCloseServiceCheck = viewModel::closeServiceCheck,
            onOpenProviders = viewModel::openProvidersModal,
            onCloseProviders = viewModel::closeProvidersModal,
            onReloadProviders = viewModel::refreshProvidersList,
            onRefreshProxyProvider = viewModel::refreshProxyProvider,
            onRefreshRuleProvider = viewModel::refreshRuleProvider,
            onNotifyCopied = onNotifyCopied,
        )
        NavDestination.PROFILES -> ProfilesScreen(
            state = state,
            onSelectProfile = viewModel::selectProfile,
            onRefreshProfile = viewModel::refreshProfile,
            onUpdateProfile = viewModel::updateProfileChecked,
            onDeleteProfile = viewModel::deleteProfile,
            onReadProfileYaml = viewModel::readProfileYamlAsync,
            onSaveProfileYaml = viewModel::saveProfileYamlChecked,
            onImportUrl = viewModel::importSubscription,
            onImportYaml = viewModel::importLocalYaml,
            onDismissDeepLink = viewModel::dismissPendingDeepLink,
            onStartTvImport = viewModel::startTvWebImport,
            onStopTvImport = viewModel::stopTvWebImport,
            onNotifyCopied = onNotifyCopied,
        )
        NavDestination.CONNECTIONS -> ConnectionsScreen(
            state = state,
            connectionsFlow = viewModel.connectionsState,
            onRefresh = viewModel::refreshConnections,
            onCloseConnection = viewModel::closeConnection,
            onCloseAll = viewModel::closeAllConnections,
            onAddQuickRule = viewModel::addCustomRule,
            onNotifyCopied = viewModel::showToast,
        )
        NavDestination.RULES -> RulesScreen(
            state = state,
            liveRulesFlow = viewModel.liveRules,
            onSelectMode = viewModel::setRoutingMode,
            onTogglePreset = viewModel::toggleRulePreset,
            onSetSplitMode = viewModel::setSplitTunnelMode,
            onApplySplitPackages = viewModel::setSplitTunnelPackages,
            onLoadInstalledApps = viewModel::loadInstalledApps,
            onAddRule = viewModel::addCustomRule,
            onUpdateRule = viewModel::updateCustomRule,
            onToggleRule = viewModel::toggleCustomRule,
            onRemoveRule = viewModel::removeCustomRule,
            onToggleBaseRule = viewModel::toggleBaseRule,
            onOverrideBaseRule = viewModel::overrideBaseRule,
            onLoadMergedRules = viewModel::loadMergedProfileRulesAsync,
        )
        NavDestination.LOGS -> LogsScreen(
            logsFlow = viewModel.logs,
            logsPaused = state.logsPaused,
            onTogglePause = viewModel::toggleLogsPaused,
            onClear = viewModel::clearLogs,
        )
        NavDestination.SETTINGS -> SettingsScreen(
            state = state,
            onSetLanguage = viewModel::setLanguage,
            onSelectThemeId = viewModel::selectThemeId,
            onSetSeasonalThemes = viewModel::setSeasonalThemes,
            onSetUseDynamicTheme = viewModel::setUseDynamicTheme,
            onSelectAppIcon = viewModel::selectAppIcon,
            onImportThemeJson = viewModel::importCustomThemeJson,
            onImportThemeFile = onImportThemeFile,
            onExportThemeTemplate = onExportThemeTemplate,
            onDeleteCustomTheme = viewModel::deleteCustomTheme,
            onPickBackgroundImage = onPickBackgroundImage,
            onClearBackgroundImage = viewModel::clearCustomBackground,
            onSetBackgroundEnabled = viewModel::setBackgroundEnabled,
            onSetGlobeTwinkle = viewModel::setGlobeTwinkle,
            onSetBackgroundBlur = viewModel::setBackgroundBlur,
            onClearLiveBackgroundBlur = viewModel::clearLiveBackgroundBlur,
            onSetTun = onSetTun,
            onSetTunEngine = viewModel::setTunEngine,
            onSetTunStack = viewModel::setTunStack,
            onSetIpv6 = viewModel::setIpv6,
            onSetAllowLan = viewModel::setAllowLan,
            onSetAutoConnectBoot = viewModel::setAutoConnectOnBoot,
            onSetAutoUpdateProfiles = viewModel::setAutoUpdateProfiles,
            onSetTvOverscan = viewModel::setTvOverscan,
            onSetSplitMode = viewModel::setSplitTunnelMode,
            onApplySplitPackages = viewModel::setSplitTunnelPackages,
            onLoadInstalledApps = viewModel::loadInstalledApps,
            onSetDnsOverride = viewModel::setDnsOverride,
            onSetDnsFakeIp = viewModel::setDnsFakeIp,
            onSetSnifferOverride = viewModel::setSnifferOverride,
            onSetSnifferEnabled = viewModel::setSnifferEnabled,
            onSetLogLevel = viewModel::setLogLevel,
            onSetUriImportAutoGroup = viewModel::setUriImportAutoGroup,
            onSetAutoTestIntervalSec = viewModel::setAutoTestIntervalSec,
            onSetAutoTestMaxNodes = viewModel::setAutoTestMaxNodes,
            onBuildActiveConfigPreview = viewModel::buildActiveConfigPreviewAsync,
            onSaveNetworkPorts = viewModel::updateNetworkPorts,
            onSaveGeoDownloadMirror = viewModel::setGeoDownloadMirror,
            onUpdateGeoDatabase = viewModel::updateGeoDatabase,
            onExportBackup = onExportBackup,
            onImportBackup = onImportBackup,
            onCheckAppUpdate = viewModel::checkAppUpdate,
            onDownloadAppUpdate = onDownloadAppUpdate,
            onRestartTour = viewModel::startTour,
        )
    }
}

@Composable
private fun IsolatedLivePageBackgroundLayer(
    source: String?,
    enabled: Boolean,
    persistedBlurPx: Int,
    liveBlurFlow: StateFlow<Int?>,
    proxyPort: Int?,
) {
    val liveBlur by liveBlurFlow.collectAsStateWithLifecycle()
    PageBackgroundLayer(
        source = source,
        enabled = enabled,
        blurPx = liveBlur ?: persistedBlurPx,
        proxyPort = proxyPort,
    )
}

@Composable
private fun PhoneDesktopTopBar(
    vpnState: VpnConnectionState,
    enableTun: Boolean,
    mode: RoutingMode,
    updateVersion: String?,
    onSelectMode: (RoutingMode) -> Unit,
    onOpenUpdate: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val statusText = vpnStatusPresentation(
        state = vpnState,
        style = VpnStatusStyle.TOP_BAR,
        enableTun = enableTun,
    ).label

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(c.sidebar)
            .statusBarsPadding()
            .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(50.dp)
                .padding(horizontal = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier.weight(1f).padding(end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Image(
                    painter = painterResource(id = R.drawable.ic_brand_druse),
                    contentDescription = "Qzyrium",
                    modifier = Modifier.size(22.dp),
                )
                Text(
                    text = "Qzyrium",
                    fontSize = 17.sp,
                    fontFamily = ScienceGothicFontFamily,
                    fontWeight = FontWeight.SemiBold,
                    color = c.foreground,
                    maxLines = 1,
                )
                Spacer(Modifier.width(2.dp))
                VpnStatusDot(state = vpnState)
                Text(
                    text = statusText,
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (!updateVersion.isNullOrBlank()) {
                    QzyriumBadge(
                        text = "v$updateVersion",
                        color = c.primary,
                        cornerRadius = 99.dp,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        horizontalPadding = 8.dp,
                        verticalPadding = 4.dp,
                        icon = Icons.Rounded.Download,
                        iconContentDescription = resStr(R.string.main_shell_update_available),
                        modifier = Modifier
                            .clip(RoundedCornerShape(99.dp))
                            .clickable(onClick = onOpenUpdate),
                    )
                }
                // Only the Desktop Rule/Global mode toggle — zero duplicate navigation icons
                DesktopRoutingToggle(
                    selected = mode,
                    onSelect = onSelectMode,
                    modifier = Modifier.tourTarget("routing"),
                )
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = dividerColor(c))
    }
}

@Composable
private fun PhoneDesktopBottomBar(
    active: NavDestination,
    hasAppUpdate: Boolean,
    onSelect: (NavDestination) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val barBg = phoneBottomBarBg(c)
    val hairline = dividerColor(c)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(barBg)
            .navigationBarsPadding()
            .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(0.8.dp)
                .background(
                    Brush.horizontalGradient(
                        colors = listOf(Color.Transparent, hairline, hairline, Color.Transparent),
                    ),
                ),
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(64.dp)
                .tourTarget("navigation")
                .padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceEvenly,
        ) {
            PHONE_BOTTOM_ITEMS.forEach { item ->
                val selected = if (item.dest == NavDestination.RULES) {
                    active == NavDestination.RULES ||
                        active == NavDestination.CONNECTIONS ||
                        active == NavDestination.LOGS
                } else {
                    active == item.dest
                }
                val itemTint by animateColorAsState(
                    targetValue = if (selected) c.primary else c.mutedForeground,
                    animationSpec = tween(durationMillis = 180),
                    label = "navItemTint",
                )
                val pillColor by animateColorAsState(
                    targetValue = if (selected) {
                        c.primary.copy(alpha = if (c.isDark) 0.16f else 0.12f)
                    } else {
                        Color.Transparent
                    },
                    animationSpec = tween(durationMillis = 200),
                    label = "navPillColor",
                )
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(12.dp))
                        .clickable { onSelect(item.dest) }
                        .padding(vertical = 6.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .width(48.dp)
                            .height(28.dp)
                            .clip(RoundedCornerShape(14.dp))
                            .background(pillColor),
                        contentAlignment = Alignment.Center,
                    ) {
                        Box {
                            Icon(
                                painter = painterResource(id = item.iconRes),
                                contentDescription = resStr(item.labelRes),
                                tint = itemTint,
                                modifier = Modifier.size(20.dp),
                            )
                            if (hasAppUpdate && item.dest == NavDestination.SETTINGS) {
                                Box(
                                    modifier = Modifier
                                        .align(Alignment.TopEnd)
                                        .size(7.dp)
                                        .clip(CircleShape)
                                        .background(c.primary),
                                )
                            }
                        }
                    }
                    Text(
                        text = resStr(item.labelRes),
                        fontSize = 11.5.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                        color = itemTint,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
