package com.qzyrium.vpn

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.annotation.DrawableRes
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.QzyriumViewModel
import com.qzyrium.vpn.ui.components.DesktopRoutingToggle
import com.qzyrium.vpn.ui.components.VpnStatusDot
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.screens.ConnectionsScreen
import com.qzyrium.vpn.ui.screens.DashboardScreen
import com.qzyrium.vpn.ui.screens.LogsScreen
import com.qzyrium.vpn.ui.screens.ProfilesScreen
import com.qzyrium.vpn.ui.screens.ProxiesScreen
import com.qzyrium.vpn.ui.screens.RulesScreen
import com.qzyrium.vpn.ui.screens.SettingsScreen
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumTheme
import com.qzyrium.vpn.ui.theme.ScienceGothicFontFamily
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.VpnIpcClient

class MainActivity : ComponentActivity() {

    companion object {
        const val EXTRA_AUTO_CONNECT = "com.qzyrium.vpn.AUTO_CONNECT"
        private const val MAX_BACKUP_IMPORT_BYTES = 20 * 1024 * 1024
        private const val MAX_THEME_IMPORT_BYTES = 256 * 1024
    }

    private val viewModel: QzyriumViewModel by viewModels()
    private var pendingAutoConnectJob: Job? = null
    private var pendingEnableTunSwitch: Boolean = false

    private fun localizedMsg(ru: String, en: String): String {
        val isRu = viewModel.uiState.value.settings.language.equals("ru", ignoreCase = true)
        return if (isRu) ru else en
    }

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) { result ->
        val wasTunSwitch = pendingEnableTunSwitch
        pendingEnableTunSwitch = false
        if (result.resultCode == RESULT_OK) {
            if (wasTunSwitch) {
                viewModel.setEnableTun(true)
            } else {
                val started = QzyriumVpnService.startVpn(this)
                if (started) {
                    VpnIpcClient.bind(this, forceRebindIfNotConnected = true)
                } else {
                    viewModel.showToast(
                        localizedMsg(
                            "Не удалось запустить VPN-сервис",
                            "Failed to start VPN service",
                        ),
                    )
                }
            }
        } else {
            viewModel.showToast(localizedMsg("Разрешение VPN отклонено", "VPN permission denied"))
        }
    }

    private var pendingInstallApk: File? = null

    private val installPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult(),
    ) {
        val pending = pendingInstallApk
        pendingInstallApk = null
        if (pending != null && pending.exists()) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O || packageManager.canRequestPackageInstalls()) {
                launchApkInstaller(pending)
            } else {
                viewModel.showToast(
                    localizedMsg(
                        "Разрешение на установку APK не предоставлено",
                        "Permission to install APKs was not granted",
                    ),
                )
            }
        }
    }

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { /* optional notification permission on Android 13+ */ }

    private val exportBackupLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val payload = viewModel.exportBackupJsonAsync()
                val out = contentResolver.openOutputStream(uri)
                    ?: throw java.io.IOException(localizedMsg("Не удалось открыть файл для записи", "Could not open destination file"))
                out.use { stream ->
                    stream.write(payload.toByteArray(Charsets.UTF_8))
                }
                viewModel.showToast(localizedMsg("Резервная копия экспортирована", "Backup exported"))
            }.onFailure { err ->
                viewModel.showToast(err.message ?: localizedMsg("Ошибка экспорта", "Export failed"))
            }
        }
    }

    private val importBackupLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val raw = readUriUtf8Bounded(uri, MAX_BACKUP_IMPORT_BYTES, "20 MiB")
                    ?: throw java.io.IOException(localizedMsg("Не удалось прочитать выбранный файл", "Could not read selected file"))
                viewModel.importBackupJson(raw)
            }.onFailure { err ->
                viewModel.showToast(err.message ?: localizedMsg("Ошибка импорта", "Import failed"))
            }
        }
    }

    private val importThemeFileLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val raw = readUriUtf8Bounded(uri, MAX_THEME_IMPORT_BYTES, "256 KiB")
                    ?: throw java.io.IOException(localizedMsg("Не удалось прочитать файл темы", "Could not read theme file"))
                viewModel.importCustomThemeJson(raw)
            }.onFailure { err ->
                viewModel.showToast(err.message ?: localizedMsg("Ошибка импорта темы", "Theme import failed"))
            }
        }
    }

    private fun readUriUtf8Bounded(uri: Uri, maxBytes: Int, limitLabel: String): String? {
        return contentResolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buf = ByteArray(16 * 1024)
            var total = 0
            while (true) {
                val n = input.read(buf)
                if (n <= 0) break
                total += n
                if (total > maxBytes) {
                    throw IllegalArgumentException(
                        localizedMsg(
                            "Файл превышает лимит $limitLabel",
                            "File exceeds $limitLabel limit",
                        ),
                    )
                }
                out.write(buf, 0, n)
            }
            out.toByteArray().toString(Charsets.UTF_8)
        }
    }

    private val exportThemeTemplateLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val payload = viewModel.sampleThemeTemplateJson()
                val out = contentResolver.openOutputStream(uri)
                    ?: throw java.io.IOException(localizedMsg("Не удалось открыть файл для записи", "Could not open destination file"))
                out.use { stream ->
                    stream.write(payload.toByteArray(Charsets.UTF_8))
                }
                viewModel.showToast(localizedMsg("Шаблон темы сохранён", "Theme template saved"))
            }.onFailure { err ->
                viewModel.showToast(err.message ?: localizedMsg("Ошибка экспорта", "Export failed"))
            }
        }
    }

    private fun launchDocumentAction(action: () -> Unit) {
        runCatching(action).onFailure {
            viewModel.showToast(
                localizedMsg(
                    "Файловый менеджер недоступен на этом устройстве",
                    "No file picker is available on this device",
                ),
            )
        }
    }

    private fun openExternalUrl(url: String) {
        runCatching {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }.onFailure {
            viewModel.showToast(
                localizedMsg(
                    "На этом устройстве не найден браузер",
                    "No browser app is available on this device",
                ),
            )
        }
    }

    private fun installDownloadedApk(apkFile: File) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
            pendingInstallApk = apkFile
            viewModel.showToast(
                localizedMsg(
                    "Разрешите установку обновлений из этого источника",
                    "Allow installing updates from this source",
                ),
            )
            val intent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:$packageName"),
            )
            runCatching { installPermissionLauncher.launch(intent) }.onFailure {
                pendingInstallApk = null
                launchApkInstaller(apkFile)
            }
            return
        }
        launchApkInstaller(apkFile)
    }

    private fun launchApkInstaller(apkFile: File) {
        runCatching {
            val uri = FileProvider.getUriForFile(
                this,
                "${BuildConfig.APPLICATION_ID}.fileprovider",
                apkFile,
            )
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, "application/vnd.android.package-archive")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            startActivity(intent)
        }.onFailure { err ->
            viewModel.showToast(
                localizedMsg(
                    "Не удалось запустить установщик: ${err.message}",
                    "Could not open package installer: ${err.message}",
                ),
            )
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        requestNotificationPermissionIfNeeded()
        if (savedInstanceState == null) {
            handleIncomingIntent(intent)
        }

        setContent {
            val state by viewModel.uiState.collectAsStateWithLifecycle()
            QzyriumTheme(
                activeThemeId = state.settings.activeThemeId,
                preference = state.settings.theme,
                customThemes = state.customThemes,
                language = state.settings.language,
            ) {
                AdaptiveQzyriumShell(
                    state = state,
                    viewModel = viewModel,
                    onToggleVpn = { toggleVpn(state.vpn.state) },
                    onSetTun = ::requestEnableTun,
                    onExportBackup = {
                        launchDocumentAction { exportBackupLauncher.launch("qzyrium-android-backup.json") }
                    },
                    onImportBackup = {
                        launchDocumentAction { importBackupLauncher.launch(arrayOf("application/json", "*/*")) }
                    },
                    onImportThemeFile = {
                        launchDocumentAction { importThemeFileLauncher.launch(arrayOf("application/json", "*/*")) }
                    },
                    onExportThemeTemplate = {
                        launchDocumentAction { exportThemeTemplateLauncher.launch("qzyrium-theme-template.json") }
                    },
                    onDownloadAppUpdate = {
                        viewModel.downloadAndInstallAppUpdate(
                            onReadyToInstall = ::installDownloadedApk,
                            onFallbackOpenUrl = ::openExternalUrl,
                        )
                    },
                )
            }
        }
    }

    override fun onStart() {
        super.onStart()
        viewModel.onAppForegroundChanged(true)
    }

    override fun onStop() {
        super.onStop()
        viewModel.onAppForegroundChanged(false)
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        viewModel.onTrimMemory(level)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        intent?.dataString?.let { uri ->
            viewModel.handleDeepLink(uri)
        }
        if (intent?.getBooleanExtra(EXTRA_AUTO_CONNECT, false) == true) {
            intent.removeExtra(EXTRA_AUTO_CONNECT)
            pendingAutoConnectJob?.cancel()
            pendingAutoConnectJob = lifecycleScope.launch {
                viewModel.uiState.first { it.initialDataLoaded }
                startVpnWithPermissionCheck()
            }
        }
    }

    private fun toggleVpn(currentState: VpnConnectionState) {
        if (currentState == VpnConnectionState.CONNECTED || currentState == VpnConnectionState.CONNECTING) {
            QzyriumVpnService.stopVpn(this)
        } else {
            startVpnWithPermissionCheck()
        }
    }

    private fun startVpnWithPermissionCheck() {
        val state = viewModel.uiState.value
        if (state.activeProfile == null) {
            viewModel.selectDestination(NavDestination.PROFILES)
            viewModel.showToast(localizedMsg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
            return
        }
        if (state.settings.enableTun) {
            val prepareIntent = runCatching { VpnService.prepare(this) }.getOrNull()
            if (prepareIntent != null) {
                runCatching { vpnPermissionLauncher.launch(prepareIntent) }.onFailure {
                    viewModel.showToast(
                        localizedMsg(
                            "Системный диалог VPN недоступен на этом устройстве",
                            "System VPN permission dialog is unavailable on this device",
                        ),
                    )
                }
                return
            }
        }
        val started = QzyriumVpnService.startVpn(this)
        if (started) {
            VpnIpcClient.bind(this, forceRebindIfNotConnected = true)
        } else {
            viewModel.showToast(
                localizedMsg(
                    "Не удалось запустить VPN-сервис",
                    "Failed to start VPN service",
                ),
            )
        }
    }

    private fun requestEnableTun(enabled: Boolean) {
        val state = viewModel.uiState.value
        val activeVpn = state.vpn.state == VpnConnectionState.CONNECTED ||
            state.vpn.state == VpnConnectionState.CONNECTING
        if (enabled && activeVpn) {
            val prepareIntent = runCatching { VpnService.prepare(this) }.getOrNull()
            if (prepareIntent != null) {
                pendingEnableTunSwitch = true
                runCatching { vpnPermissionLauncher.launch(prepareIntent) }.onFailure {
                    pendingEnableTunSwitch = false
                    viewModel.showToast(
                        localizedMsg(
                            "Системный диалог VPN недоступен на этом устройстве",
                            "System VPN permission dialog is unavailable on this device",
                        ),
                    )
                }
                return
            }
        }
        viewModel.setEnableTun(enabled)
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}

private data class NavItemSpec(
    val dest: NavDestination,
    val labelRu: String,
    val labelEn: String,
    @DrawableRes val iconRes: Int,
)

// Exact Desktop sidebar workspace group & Tabler icons (`crates/qzyrium-gpui/src/components/sidebar.rs`)
private val DESKTOP_WORKSPACE_ITEMS = listOf(
    NavItemSpec(NavDestination.DASHBOARD, "Обзор", "Overview", R.drawable.ic_tabler_home),
    NavItemSpec(NavDestination.PROXIES, "Прокси", "Proxies", R.drawable.ic_tabler_server_2),
    NavItemSpec(NavDestination.PROFILES, "Профили", "Profiles", R.drawable.ic_tabler_files),
    NavItemSpec(NavDestination.CONNECTIONS, "Подключения", "Connections", R.drawable.ic_tabler_plug_connected),
    NavItemSpec(NavDestination.RULES, "Правила", "Rules", R.drawable.ic_tabler_route),
    NavItemSpec(NavDestination.LOGS, "Логи", "Logs", R.drawable.ic_tabler_list_details),
)

private val SETTINGS_ITEM = NavItemSpec(
    NavDestination.SETTINGS,
    "Настройки",
    "Settings",
    R.drawable.ic_tabler_settings,
)

private val PHONE_BOTTOM_ITEMS = listOf(
    NavItemSpec(NavDestination.DASHBOARD, "Обзор", "Overview", R.drawable.ic_tabler_home),
    NavItemSpec(NavDestination.PROXIES, "Прокси", "Proxies", R.drawable.ic_tabler_server_2),
    NavItemSpec(NavDestination.PROFILES, "Профили", "Profiles", R.drawable.ic_tabler_files),
    NavItemSpec(NavDestination.RULES, "Сеть", "Network", R.drawable.ic_tabler_plug_connected),
    NavItemSpec(NavDestination.SETTINGS, "Настройки", "Settings", R.drawable.ic_tabler_settings),
)

@Composable
private fun AdaptiveQzyriumShell(
    state: QzyriumUiState,
    viewModel: QzyriumViewModel,
    onToggleVpn: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onExportBackup: () -> Unit,
    onImportBackup: () -> Unit,
    onImportThemeFile: () -> Unit,
    onExportThemeTemplate: () -> Unit,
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

    LaunchedEffect(state.toastMessage) {
        val msg = state.toastMessage
        if (!msg.isNullOrBlank()) {
            snackbarHostState.showSnackbar(msg)
            viewModel.clearToast(msg)
        }
    }

    val isWide = deviceClass != UiDeviceClass.PHONE

    Scaffold(
        containerColor = c.background,
        snackbarHost = { SnackbarHost(snackbarHostState) },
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
        val contentBody: @Composable (Modifier) -> Unit = { contentMod ->
            Box(modifier = contentMod) {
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
                                .padding(horizontal = 12.dp),
                        ) {
                            val phoneSubTabs = remember {
                                listOf(
                                    Triple(NavDestination.RULES, "Правила", "Rules"),
                                    Triple(NavDestination.CONNECTIONS, "Подключения", "Connections"),
                                    Triple(NavDestination.LOGS, "Логи", "Logs"),
                                )
                            }
                            phoneSubTabs.forEach { (dest, ru, en) ->
                                val activeSub = state.activeDestination == dest
                                Column(
                                    modifier = Modifier
                                        .weight(1f)
                                        .clickable { viewModel.selectDestination(dest) }
                                        .padding(top = 10.dp),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Text(
                                        text = tr(ru, en),
                                        fontSize = 15.sp,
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
                        HorizontalDivider(thickness = 0.5.dp, color = c.foreground.copy(alpha = 0.06f))
                        Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                            when (state.activeDestination) {
                                NavDestination.CONNECTIONS -> ConnectionsScreen(
                                    state = state,
                                    onRefresh = viewModel::refreshConnections,
                                    onCloseConnection = viewModel::closeConnection,
                                    onCloseAll = viewModel::closeAllConnections,
                                    onAddQuickRule = viewModel::addCustomRule,
                                )
                                NavDestination.LOGS -> LogsScreen(
                                    state = state,
                                    onTogglePause = viewModel::toggleLogsPaused,
                                    onClear = viewModel::clearLogs,
                                )
                                else -> RulesScreen(
                                    state = state,
                                    onSelectMode = viewModel::setRoutingMode,
                                    onTogglePreset = viewModel::toggleRulePreset,
                                    onSetSplitMode = viewModel::setSplitTunnelMode,
                                    onToggleSplitPackage = viewModel::toggleSplitTunnelPackage,
                                    onLoadInstalledApps = viewModel::loadInstalledApps,
                                    onAddRule = viewModel::addCustomRule,
                                    onToggleRule = viewModel::toggleCustomRule,
                                    onRemoveRule = viewModel::removeCustomRule,
                                )
                            }
                        }
                    }
                } else {
                    when (state.activeDestination) {
                        NavDestination.DASHBOARD -> DashboardScreen(
                            state = state,
                            onToggleVpn = onToggleVpn,
                            onSelectMode = viewModel::setRoutingMode,
                            onNavigate = viewModel::selectDestination,
                            onSetSheetCollapsed = viewModel::setDashboardSheetCollapsed,
                            onOpenTvImport = {
                                viewModel.selectDestination(NavDestination.PROFILES)
                                viewModel.startTvWebImport()
                            },
                        )
                        NavDestination.PROXIES -> ProxiesScreen(
                            state = state,
                            onSelectNode = viewModel::selectProxyNode,
                            onTestGroupDelays = viewModel::testGroupDelays,
                            onTestAllDelays = viewModel::testAllGroupsDelays,
                            onOpenServiceCheck = viewModel::openAndRunServiceCheck,
                            onCloseServiceCheck = viewModel::closeServiceCheck,
                        )
                        NavDestination.PROFILES -> ProfilesScreen(
                            state = state,
                            onSelectProfile = viewModel::selectProfile,
                            onRefreshProfile = viewModel::refreshProfile,
                            onDeleteProfile = viewModel::deleteProfile,
                            onReadProfileYaml = viewModel::readProfileYamlAsync,
                            onSaveProfileYaml = viewModel::saveProfileYamlChecked,
                            onImportUrl = viewModel::importSubscription,
                            onImportYaml = viewModel::importLocalYaml,
                            onDismissDeepLink = viewModel::dismissPendingDeepLink,
                            onStartTvImport = viewModel::startTvWebImport,
                            onStopTvImport = viewModel::stopTvWebImport,
                        )
                        NavDestination.CONNECTIONS -> ConnectionsScreen(
                            state = state,
                            onRefresh = viewModel::refreshConnections,
                            onCloseConnection = viewModel::closeConnection,
                            onCloseAll = viewModel::closeAllConnections,
                            onAddQuickRule = viewModel::addCustomRule,
                        )
                        NavDestination.RULES -> RulesScreen(
                            state = state,
                            onSelectMode = viewModel::setRoutingMode,
                            onTogglePreset = viewModel::toggleRulePreset,
                            onSetSplitMode = viewModel::setSplitTunnelMode,
                            onToggleSplitPackage = viewModel::toggleSplitTunnelPackage,
                            onLoadInstalledApps = viewModel::loadInstalledApps,
                            onAddRule = viewModel::addCustomRule,
                            onToggleRule = viewModel::toggleCustomRule,
                            onRemoveRule = viewModel::removeCustomRule,
                        )
                        NavDestination.LOGS -> LogsScreen(
                            state = state,
                            onTogglePause = viewModel::toggleLogsPaused,
                            onClear = viewModel::clearLogs,
                        )
                        NavDestination.SETTINGS -> SettingsScreen(
                            state = state,
                            onSetLanguage = viewModel::setLanguage,
                            onSelectThemeId = viewModel::selectThemeId,
                            onSelectAppIcon = viewModel::selectAppIcon,
                            onImportThemeJson = viewModel::importCustomThemeJson,
                            onImportThemeFile = onImportThemeFile,
                            onExportThemeTemplate = onExportThemeTemplate,
                            onDeleteCustomTheme = viewModel::deleteCustomTheme,
                            onSetTun = onSetTun,
                            onSetIpv6 = viewModel::setIpv6,
                            onSetAllowLan = viewModel::setAllowLan,
                            onSetAutoConnectBoot = viewModel::setAutoConnectOnBoot,
                            onSetTvOverscan = viewModel::setTvOverscan,
                            onSetSplitMode = viewModel::setSplitTunnelMode,
                            onToggleSplitPackage = viewModel::toggleSplitTunnelPackage,
                            onLoadInstalledApps = viewModel::loadInstalledApps,
                            onSetDnsOverride = viewModel::setDnsOverride,
                            onSetDnsFakeIp = viewModel::setDnsFakeIp,
                            onSetSnifferOverride = viewModel::setSnifferOverride,
                            onSetSnifferEnabled = viewModel::setSnifferEnabled,
                            onSaveNetworkPorts = viewModel::updateNetworkPorts,
                            onDownloadGeo = viewModel::downloadGeodata,
                            onExportBackup = onExportBackup,
                            onImportBackup = onImportBackup,
                            onCheckAppUpdate = viewModel::checkAppUpdate,
                            onDownloadAppUpdate = onDownloadAppUpdate,
                        )
                    }
                }
            }
        }

        when (deviceClass) {
            UiDeviceClass.TV -> {
                // Authentic Android TV Overlay Rail: content never jumps/reflows when rail opens!
                val overscanH = if (state.settings.tvOverscanPadding) 28.dp else 0.dp
                val overscanV = if (state.settings.tvOverscanPadding) 16.dp else 0.dp
                val railCollapsedWidth = 68.dp + overscanH
                val scrimAlpha by animateFloatAsState(
                    targetValue = if (sidebarHasFocus) 0.42f else 0f,
                    animationSpec = tween(180),
                    label = "tvScrim",
                )
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(c.background),
                ) {
                    // Fixed-width content slot (never shifts or clips when sidebar opens!)
                    contentBody(
                        Modifier
                            .fillMaxSize()
                            .padding(start = railCollapsedWidth, end = overscanH, top = overscanV, bottom = overscanV),
                    )

                    if (scrimAlpha > 0.01f) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(start = railCollapsedWidth)
                                .background(Color.Black.copy(alpha = scrimAlpha)),
                        )
                    }

                    // Edge-to-edge sidebar background overlaying left edge cleanly
                    Row(
                        modifier = Modifier
                            .align(Alignment.CenterStart)
                            .fillMaxHeight(),
                    ) {
                        DesktopSidebar(
                            active = state.activeDestination,
                            vpnState = state.vpn.state,
                            enableTun = state.settings.enableTun,
                            mode = state.settings.mode,
                            updateVersion = state.appUpdateVersion,
                            collapsibleTvRail = true,
                            sidebarHasFocus = sidebarHasFocus,
                            extraStartPadding = overscanH,
                            extraVerticalPadding = overscanV,
                            sidebarFocusRequester = sidebarFocus,
                            onFocusStateChange = { sidebarHasFocus = it },
                            onSelect = viewModel::selectDestination,
                            onSelectMode = viewModel::setRoutingMode,
                        )
                        VerticalDivider(thickness = 1.dp, color = c.sidebarBorder)
                    }
                }
            }
            UiDeviceClass.TABLET -> {
                Row(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(c.background)
                        .safeDrawingPadding(),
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
                        extraVerticalPadding = 0.dp,
                        sidebarFocusRequester = sidebarFocus,
                        onFocusStateChange = { sidebarHasFocus = it },
                        onSelect = viewModel::selectDestination,
                        onSelectMode = viewModel::setRoutingMode,
                    )
                    VerticalDivider(thickness = 1.dp, color = c.sidebarBorder)
                    contentBody(Modifier.weight(1f).fillMaxHeight())
                }
            }
            UiDeviceClass.PHONE -> {
                contentBody(
                    Modifier
                        .fillMaxSize()
                        .background(c.background)
                        .padding(innerPadding),
                )
            }
        }
    }
}

@Composable
private fun DesktopSidebar(
    active: NavDestination,
    vpnState: VpnConnectionState,
    enableTun: Boolean,
    mode: RoutingMode,
    updateVersion: String?,
    collapsibleTvRail: Boolean,
    sidebarHasFocus: Boolean,
    extraStartPadding: androidx.compose.ui.unit.Dp,
    extraVerticalPadding: androidx.compose.ui.unit.Dp,
    sidebarFocusRequester: FocusRequester,
    onFocusStateChange: (Boolean) -> Unit,
    onSelect: (NavDestination) -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val expanded = !collapsibleTvRail || sidebarHasFocus
    val sidebarWidth by animateDpAsState(
        targetValue = (if (expanded) 224.dp else 68.dp) + extraStartPadding,
        animationSpec = tween(180),
        label = "tvRailWidth",
    )
    val showLabels = sidebarWidth >= (150.dp + extraStartPadding)

    val statusText = when (vpnState) {
        VpnConnectionState.CONNECTED -> if (enableTun) tr("TUN-режим", "TUN mode") else tr("VPN вкл.", "VPN on")
        VpnConnectionState.CONNECTING -> tr("Запуск…", "Starting…")
        VpnConnectionState.ERROR -> tr("Ошибка", "Error")
        VpnConnectionState.DISCONNECTED -> tr("Отключено", "Disconnected")
    }

    Column(
        modifier = Modifier
            .width(sidebarWidth)
            .fillMaxHeight()
            .onFocusChanged { onFocusStateChange(it.hasFocus) }
            .background(c.sidebar)
            .padding(
                start = (if (expanded) 10.dp else 8.dp) + extraStartPadding,
                end = if (expanded) 10.dp else 8.dp,
                top = 10.dp + extraVerticalPadding,
                bottom = 10.dp + extraVerticalPadding,
            ),
        horizontalAlignment = if (expanded) Alignment.Start else Alignment.CenterHorizontally,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(40.dp)
                .padding(horizontal = if (expanded) 8.dp else 0.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = if (expanded) Arrangement.spacedBy(10.dp) else Arrangement.Center,
        ) {
            Image(
                painter = painterResource(id = R.drawable.ic_brand_druse),
                contentDescription = "Qzyrium",
                modifier = Modifier.size(26.dp),
            )
            if (showLabels) {
                Text(
                    text = "Qzyrium Clash",
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = c.sidebarForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Spacer(Modifier.height(10.dp))

        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            DESKTOP_WORKSPACE_ITEMS.forEach { item ->
                DesktopSidebarNavRow(
                    item = item,
                    selected = active == item.dest,
                    showLabel = showLabels,
                    focusRequester = if (active == item.dest) sidebarFocusRequester else null,
                    onClick = { onSelect(item.dest) },
                )
            }
        }

        Spacer(Modifier.height(8.dp))

        if (!updateVersion.isNullOrBlank()) {
            var updFocused by remember { mutableStateOf(false) }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(40.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(
                        if (updFocused) c.primary.copy(alpha = 0.24f) else c.primary.copy(alpha = 0.14f),
                    )
                    .border(
                        width = if (updFocused) 2.dp else 1.dp,
                        color = if (updFocused) c.primary else c.primary.copy(alpha = 0.35f),
                        shape = RoundedCornerShape(8.dp),
                    )
                    .dpadClickable(
                        onFocusChange = { updFocused = it },
                        onClick = { onSelect(NavDestination.SETTINGS) },
                    )
                    .padding(horizontal = if (showLabels) 10.dp else 0.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = if (showLabels) Arrangement.spacedBy(10.dp) else Arrangement.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.Download,
                    contentDescription = tr("Доступно обновление v$updateVersion", "Update v$updateVersion available"),
                    tint = c.primary,
                    modifier = Modifier.size(18.dp),
                )
                if (showLabels) {
                    Text(
                        text = "v$updateVersion",
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.primary,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Spacer(Modifier.height(6.dp))
        }

        DesktopSidebarNavRow(
            item = SETTINGS_ITEM,
            selected = active == NavDestination.SETTINGS,
            showLabel = showLabels,
            focusRequester = if (active == NavDestination.SETTINGS) sidebarFocusRequester else null,
            onClick = { onSelect(NavDestination.SETTINGS) },
        )

        Spacer(Modifier.height(10.dp))
        HorizontalDivider(thickness = 0.5.dp, color = c.foreground.copy(alpha = 0.06f))
        Spacer(Modifier.height(10.dp))

        if (showLabels) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    VpnStatusDot(state = vpnState)
                    Text(
                        text = statusText,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                DesktopRoutingToggle(
                    selected = mode,
                    onSelect = onSelectMode,
                )
            }
        } else {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(34.dp),
                contentAlignment = Alignment.Center,
            ) {
                VpnStatusDot(state = vpnState)
            }
        }
    }
}

@Composable
private fun DesktopSidebarNavRow(
    item: NavItemSpec,
    selected: Boolean,
    showLabel: Boolean,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val baseMod = if (focusRequester != null) {
        Modifier.focusRequester(focusRequester)
    } else {
        Modifier
    }

    Row(
        modifier = baseMod
            .fillMaxWidth()
            .height(42.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(
                when {
                    focused -> c.primary.copy(alpha = 0.18f)
                    selected -> c.sidebarAccent
                    else -> Color.Transparent
                },
            )
            .then(
                if (focused) {
                    Modifier.border(2.dp, c.primary, RoundedCornerShape(8.dp))
                } else if (selected && !showLabel) {
                    Modifier.border(1.dp, c.primary.copy(alpha = 0.45f), RoundedCornerShape(8.dp))
                } else {
                    Modifier
                },
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
            .padding(horizontal = if (showLabel) 10.dp else 0.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = if (showLabel) Arrangement.spacedBy(10.dp) else Arrangement.Center,
    ) {
        Icon(
            painter = painterResource(id = item.iconRes),
            contentDescription = tr(item.labelRu, item.labelEn),
            tint = if (selected || focused) c.sidebarPrimary else c.mutedForeground,
            modifier = Modifier.size(19.dp),
        )
        if (showLabel) {
            Text(
                text = tr(item.labelRu, item.labelEn),
                fontSize = 15.sp,
                fontWeight = if (selected || focused) FontWeight.SemiBold else FontWeight.Normal,
                color = if (selected || focused) c.foreground else c.mutedForeground,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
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
    val statusText = when (vpnState) {
        VpnConnectionState.CONNECTED -> if (enableTun) "TUN" else "VPN"
        VpnConnectionState.CONNECTING -> tr("Запуск…", "Starting…")
        VpnConnectionState.ERROR -> tr("Ошибка", "Error")
        VpnConnectionState.DISCONNECTED -> tr("Отключено", "Offline")
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(c.sidebar)
            .statusBarsPadding(),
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
                    Row(
                        modifier = Modifier
                            .clip(RoundedCornerShape(99.dp))
                            .background(c.primary.copy(alpha = 0.14f))
                            .border(1.dp, c.primary.copy(alpha = 0.35f), RoundedCornerShape(99.dp))
                            .clickable(onClick = onOpenUpdate)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Download,
                            contentDescription = tr("Доступно обновление", "Update available"),
                            tint = c.primary,
                            modifier = Modifier.size(13.dp),
                        )
                        Text(
                            text = "v$updateVersion",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = c.primary,
                            maxLines = 1,
                        )
                    }
                }
                // Only the Desktop Rule/Global mode toggle — zero duplicate navigation icons
                DesktopRoutingToggle(
                    selected = mode,
                    onSelect = onSelectMode,
                )
            }
        }
        HorizontalDivider(thickness = 0.5.dp, color = c.foreground.copy(alpha = 0.06f))
    }
}

@Composable
private fun PhoneDesktopBottomBar(
    active: NavDestination,
    hasAppUpdate: Boolean,
    onSelect: (NavDestination) -> Unit,
) {
    val c = LocalQzyriumColors.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(c.sidebar)
            .navigationBarsPadding(),
    ) {
        HorizontalDivider(thickness = 0.5.dp, color = c.foreground.copy(alpha = 0.06f))
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(60.dp)
                .padding(horizontal = 4.dp),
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
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .clickable { onSelect(item.dest) }
                        .padding(vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Box {
                        Icon(
                            painter = painterResource(id = item.iconRes),
                            contentDescription = tr(item.labelRu, item.labelEn),
                            tint = if (selected) c.primary else c.mutedForeground,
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
                    Text(
                        text = tr(item.labelRu, item.labelEn),
                        fontSize = 12.sp,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                        color = if (selected) c.primary else c.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
