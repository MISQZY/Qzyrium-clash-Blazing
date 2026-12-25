package com.qzyrium.vpn

import android.Manifest
import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import com.qzyrium.vpn.ui.AdaptiveQzyriumShell
import com.qzyrium.vpn.ui.PendingUpdateAction
import com.qzyrium.vpn.ui.QzyriumViewModel
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumTheme
import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import java.io.File
import java.io.OutputStreamWriter
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference

class MainActivity : ComponentActivity() {

    companion object {
        private const val EXTRA_INTERNAL_AUTO_CONNECT_TOKEN = "com.qzyrium.vpn.INTERNAL_AUTO_CONNECT_TOKEN"
        private const val STATE_PENDING_BACKUP_REQUIRE_ENCRYPTION = "pending_backup_require_encryption"
        private const val STATE_PENDING_BACKUP_IMPORT_PASSWORD_EXPECTED = "pending_backup_import_password_expected"
        private const val STATE_PENDING_ENABLE_TUN_SWITCH = "pending_enable_tun_switch"
        private const val STATE_PENDING_INSTALL_APK_PATH = "pending_install_apk_path"
        private val pendingAutoConnectToken = AtomicReference<String?>(null)

        internal fun createInternalAutoConnectIntent(context: Context): Intent {
            val token = UUID.randomUUID().toString()
            pendingAutoConnectToken.set(token)
            return Intent(context, MainActivity::class.java).apply {
                putExtra(EXTRA_INTERNAL_AUTO_CONNECT_TOKEN, token)
            }
        }
    }

    private val viewModel: QzyriumViewModel by viewModels()
    private var pendingAutoConnectJob: Job? = null
    private var pendingEnableTunSwitch: Boolean = false
    private var restoredPendingBackupRequireEncryption: Boolean = false
    private var restoredPendingBackupImportPasswordExpected: Boolean = false

    private fun clearPendingBackupState() {
        restoredPendingBackupRequireEncryption = false
        restoredPendingBackupImportPasswordExpected = false
        viewModel.clearPendingBackup()
    }

    private fun resolveConfinedUpdateApk(rawPath: String?): File? {
        val trimmed = rawPath?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        val updatesDir = runCatching { File(cacheDir, "updates").canonicalFile }.getOrNull() ?: return null
        val candidate = runCatching { File(trimmed).canonicalFile }.getOrNull() ?: return null
        val prefix = updatesDir.path.trimEnd(File.separatorChar) + File.separatorChar
        return candidate.takeIf { it.path.startsWith(prefix) && it.isFile }
    }

    private fun str(@StringRes id: Int, vararg args: Any): String {
        val ctx = localizedContext(this, viewModel.uiState.value.settings.language)
        return if (args.isEmpty()) ctx.getString(id) else ctx.getString(id, *args)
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
                startVpnServiceAndBind()
            }
        } else {
            viewModel.showToast(str(R.string.main_vpn_permission_denied))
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
                viewModel.showToast(str(R.string.main_apk_install_permission_denied))
            }
        }
    }

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { /* optional notification permission on Android 13+ */ }

    private fun registerJsonExportLauncher(
        @StringRes successMsgId: Int,
        onCancel: () -> Unit = {},
        loadPayload: suspend () -> String,
    ) = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) {
            onCancel()
            return@registerForActivityResult
        }
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val payload = loadPayload()
                val out = contentResolver.openOutputStream(uri)
                    ?: throw java.io.IOException(str(R.string.main_export_open_dest_failed))
                out.use { stream ->
                    OutputStreamWriter(stream, Charsets.UTF_8).buffered().use { writer ->
                        writer.write(payload)
                        writer.flush()
                    }
                }
                viewModel.showToast(str(successMsgId))
            }.onFailure { err ->
                viewModel.showToast(err.message ?: str(R.string.main_export_failed))
            }
        }
    }

    private fun registerJsonImportLauncher(
        maxBytes: Long,
        limitLabel: String,
        @StringRes readErrId: Int,
        @StringRes failErrId: Int,
        onCancel: () -> Unit = {},
        onImport: (String) -> Unit,
    ) = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) {
            onCancel()
            return@registerForActivityResult
        }
        lifecycleScope.launch(Dispatchers.IO) {
            runCatching {
                val raw = FileIoUtils.readUriUtf8Bounded(
                    contentResolver = contentResolver,
                    uri = uri,
                    maxBytes = maxBytes,
                    limitErrorMessage = {
                        str(R.string.main_import_file_exceeds_limit, limitLabel)
                    },
                ) ?: throw java.io.IOException(str(readErrId))
                onImport(raw)
            }.onFailure { err ->
                onCancel()
                viewModel.showToast(err.message ?: str(failErrId))
            }
        }
    }

    private val exportBackupLauncher = registerJsonExportLauncher(
        successMsgId = R.string.main_backup_exported,
        onCancel = { clearPendingBackupState() },
        loadPayload = {
            val requireEncryption =
                viewModel.pendingBackupRequireEncryption || restoredPendingBackupRequireEncryption
            val pw = viewModel.pendingBackupPassword
            clearPendingBackupState()
            if (requireEncryption && pw.isNullOrEmpty()) {
                throw IllegalStateException(str(R.string.main_backup_encryption_password_cleared))
            }
            viewModel.exportBackupJsonAsync(pw)
        },
    )

    private val importBackupLauncher = registerJsonImportLauncher(
        maxBytes = AppRepository.MAX_BACKUP_IMPORT_BYTES,
        limitLabel = "100 MiB",
        readErrId = R.string.main_backup_read_file_failed,
        failErrId = R.string.main_import_failed,
        onCancel = { clearPendingBackupState() },
        onImport = {
            val passwordExpected = restoredPendingBackupImportPasswordExpected
            val pw = viewModel.pendingBackupPassword
            clearPendingBackupState()
            if (passwordExpected && pw.isNullOrEmpty()) {
                viewModel.showToast(str(R.string.main_backup_import_password_cleared))
            } else {
                viewModel.importBackupJson(it, pw)
            }
        },
    )

    private val importThemeFileLauncher = registerJsonImportLauncher(
        maxBytes = AppConstants.MAX_THEME_IMPORT_BYTES.toLong(),
        limitLabel = "256 KiB",
        readErrId = R.string.main_theme_read_file_failed,
        failErrId = R.string.main_theme_import_failed,
        onImport = { viewModel.importCustomThemeJson(it) },
    )

    private val exportThemeTemplateLauncher = registerJsonExportLauncher(
        successMsgId = R.string.main_theme_template_saved,
        loadPayload = { viewModel.sampleThemeTemplateJson() },
    )

    private val pickBackgroundImageLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        if (uri != null) {
            viewModel.prepareCustomBackgroundFromUri(uri)
        }
    }

    private fun launchDocumentAction(
        onFailure: () -> Unit = {},
        action: () -> Unit,
    ) {
        runCatching(action).onFailure {
            onFailure()
            viewModel.showToast(str(R.string.main_file_picker_unavailable))
        }
    }

    private fun openExternalUrl(url: String) {
        val trimmed = url.trim()
        if (!SafeImageLoader.isValidHttpsExternalUrl(trimmed)) {
            viewModel.showToast(str(R.string.main_blocked_unsafe_url))
            return
        }
        runCatching {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)))
        }.onFailure {
            viewModel.showToast(str(R.string.main_browser_unavailable))
        }
    }

    private fun installDownloadedApk(apkFile: File) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !packageManager.canRequestPackageInstalls()) {
            pendingInstallApk = apkFile
            viewModel.showToast(str(R.string.main_allow_install_unknown_sources))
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
            viewModel.showToast(str(R.string.main_installer_open_failed, err.message.orEmpty()))
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        restoredPendingBackupRequireEncryption =
            savedInstanceState?.getBoolean(STATE_PENDING_BACKUP_REQUIRE_ENCRYPTION, false) ?: false
        restoredPendingBackupImportPasswordExpected =
            savedInstanceState?.getBoolean(STATE_PENDING_BACKUP_IMPORT_PASSWORD_EXPECTED, false) ?: false
        pendingEnableTunSwitch =
            savedInstanceState?.getBoolean(STATE_PENDING_ENABLE_TUN_SWITCH, false) ?: false
        pendingInstallApk = resolveConfinedUpdateApk(
            savedInstanceState?.getString(STATE_PENDING_INSTALL_APK_PATH),
        )
        enableEdgeToEdge()
        requestNotificationPermissionIfNeeded()
        if (savedInstanceState == null) {
            handleIncomingIntent(intent)
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                viewModel.updateActions.collect { action ->
                    when (action) {
                        is PendingUpdateAction.InstallApk -> installDownloadedApk(action.file)
                        is PendingUpdateAction.OpenUrl -> openExternalUrl(action.url)
                    }
                }
            }
        }

        setContent {
            val initialDataLoaded by remember(viewModel) {
                viewModel.uiState.map { it.initialDataLoaded }.distinctUntilChanged()
            }.collectAsStateWithLifecycle(initialValue = false)
            if (!initialDataLoaded) {
                // Avoid mounting QzyriumTheme with default dark/dynamic settings before disk load
                // finishes so status-bar icon brightness and background do not flash on cold start.
                Box(modifier = Modifier.fillMaxSize())
            } else {
                val themeState by viewModel.rootThemeState.collectAsStateWithLifecycle()
                QzyriumTheme(
                    activeThemeId = themeState.activeThemeId,
                    preference = themeState.theme,
                    customThemes = themeState.customThemes,
                    language = themeState.language,
                    useDynamicTheme = themeState.useDynamicTheme,
                    seasonalThemes = themeState.seasonalThemes,
                ) {
                    QzyriumAppHost()
                }
            }
        }
    }

    @Composable
    private fun QzyriumAppHost() {
        val state by viewModel.uiState.collectAsStateWithLifecycle()
        if (!state.initialDataLoaded) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(LocalQzyriumColors.current.background),
            )
            return
        }
        val onToggleVpn = remember(viewModel) { { toggleVpn(viewModel.uiState.value.vpn.state) } }
        val onSetTun = remember(this) { ::requestEnableTun }
        val onExportBackup = remember(viewModel) {
            { password: String ->
                viewModel.prepareBackupExport(password)
                restoredPendingBackupRequireEncryption = password.isNotEmpty()
                restoredPendingBackupImportPasswordExpected = false
                val filename = if (password.isNotEmpty()) {
                    "qzyrium-android-backup-encrypted.json"
                } else {
                    "qzyrium-android-backup.json"
                }
                launchDocumentAction(onFailure = ::clearPendingBackupState) {
                    exportBackupLauncher.launch(filename)
                }
            }
        }
        val onImportBackup = remember(viewModel) {
            { password: String ->
                viewModel.prepareBackupImport(password)
                restoredPendingBackupRequireEncryption = false
                restoredPendingBackupImportPasswordExpected = password.isNotEmpty()
                launchDocumentAction(onFailure = ::clearPendingBackupState) {
                    importBackupLauncher.launch(arrayOf("application/json", "*/*"))
                }
            }
        }
        val onImportThemeFile = remember(this) {
            {
                launchDocumentAction { importThemeFileLauncher.launch(arrayOf("application/json", "*/*")) }
            }
        }
        val onExportThemeTemplate = remember(this) {
            {
                launchDocumentAction { exportThemeTemplateLauncher.launch("qzyrium-theme-template.json") }
            }
        }
        val onPickBackgroundImage = remember(this) {
            {
                launchDocumentAction { pickBackgroundImageLauncher.launch(arrayOf("image/*")) }
            }
        }
        val onDownloadAppUpdate = remember(viewModel) {
            {
                viewModel.downloadAndInstallAppUpdate()
            }
        }
        AdaptiveQzyriumShell(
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

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(
            STATE_PENDING_BACKUP_REQUIRE_ENCRYPTION,
            viewModel.pendingBackupRequireEncryption || restoredPendingBackupRequireEncryption,
        )
        outState.putBoolean(
            STATE_PENDING_BACKUP_IMPORT_PASSWORD_EXPECTED,
            restoredPendingBackupImportPasswordExpected,
        )
        outState.putBoolean(STATE_PENDING_ENABLE_TUN_SWITCH, pendingEnableTunSwitch)
        pendingInstallApk?.absolutePath?.let { path ->
            outState.putString(STATE_PENDING_INSTALL_APK_PATH, path)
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
        if (intent == null) return
        if (intent.action == Intent.ACTION_VIEW) {
            intent.dataString?.let { uri ->
                viewModel.handleDeepLink(uri)
            }
        }
        val incomingToken = intent.getStringExtra(EXTRA_INTERNAL_AUTO_CONNECT_TOKEN)
        if (!incomingToken.isNullOrEmpty()) {
            intent.removeExtra(EXTRA_INTERNAL_AUTO_CONNECT_TOKEN)
            if (pendingAutoConnectToken.compareAndSet(incomingToken, null)) {
                pendingAutoConnectJob?.cancel()
                pendingAutoConnectJob = lifecycleScope.launch {
                    viewModel.uiState.first { it.initialDataLoaded }
                    if (!viewModel.uiState.value.vpn.state.isActive) {
                        startVpnWithPermissionCheck()
                    }
                }
            }
        }
    }

    private fun toggleVpn(currentState: VpnConnectionState) {
        if (currentState.isActive) {
            QzyriumVpnService.stopVpn(this)
        } else {
            startVpnWithPermissionCheck()
        }
    }

    private fun startVpnServiceAndBind() {
        val started = QzyriumVpnService.startVpn(this)
        if (started) {
            VpnIpcClient.bind(this, forceRebindIfNotConnected = true)
        } else {
            viewModel.showToast(str(R.string.main_vpn_service_start_failed))
        }
    }

    /**
     * Launches Android's system VPN consent dialog if needed. Returns `true` when permission
     * flow was started (caller should defer the VPN action until `vpnPermissionLauncher` completes).
     */
    private fun prepareVpnPermissionIfNeeded(forTunSwitch: Boolean = false): Boolean {
        val prepareIntent = runCatching { VpnService.prepare(this) }.getOrNull() ?: return false
        pendingEnableTunSwitch = forTunSwitch
        runCatching { vpnPermissionLauncher.launch(prepareIntent) }.onFailure {
            pendingEnableTunSwitch = false
            viewModel.showToast(str(R.string.main_vpn_dialog_unavailable))
        }
        return true
    }

    private fun startVpnWithPermissionCheck() {
        val state = viewModel.uiState.value
        if (state.activeProfile == null) {
            viewModel.selectDestination(NavDestination.PROFILES)
            viewModel.showToast(str(R.string.main_add_subscription_first))
            return
        }
        if (state.settings.enableTun && prepareVpnPermissionIfNeeded(forTunSwitch = false)) {
            return
        }
        startVpnServiceAndBind()
    }

    private fun requestEnableTun(enabled: Boolean) {
        if (enabled && viewModel.uiState.value.vpn.state.isActive && prepareVpnPermissionIfNeeded(forTunSwitch = true)) {
            return
        }
        viewModel.setEnableTun(enabled)
    }

    private fun isTelevision(): Boolean {
        val uiModeManager = getSystemService(UiModeManager::class.java)
        if (uiModeManager?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION) {
            return true
        }
        return packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (isTelevision()) return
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
