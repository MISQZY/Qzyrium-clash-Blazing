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
import androidx.compose.runtime.getValue
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import com.qzyrium.vpn.ui.AdaptiveQzyriumShell
import com.qzyrium.vpn.ui.PendingUpdateAction
import com.qzyrium.vpn.ui.QzyriumViewModel
import com.qzyrium.vpn.ui.theme.QzyriumTheme
import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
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
                startVpnServiceAndBind()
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

    private fun registerJsonExportLauncher(
        successRu: String,
        successEn: String,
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
                    ?: throw java.io.IOException(localizedMsg("Не удалось открыть файл для записи", "Could not open destination file"))
                out.use { stream ->
                    OutputStreamWriter(stream, Charsets.UTF_8).buffered().use { writer ->
                        writer.write(payload)
                        writer.flush()
                    }
                }
                viewModel.showToast(localizedMsg(successRu, successEn))
            }.onFailure { err ->
                viewModel.showToast(err.message ?: localizedMsg("Ошибка экспорта", "Export failed"))
            }
        }
    }

    private fun registerJsonImportLauncher(
        maxBytes: Long,
        limitLabel: String,
        readErrRu: String,
        readErrEn: String,
        failErrRu: String,
        failErrEn: String,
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
                        localizedMsg(
                            "Файл превышает лимит $limitLabel",
                            "File exceeds $limitLabel limit",
                        )
                    },
                ) ?: throw java.io.IOException(localizedMsg(readErrRu, readErrEn))
                onImport(raw)
            }.onFailure { err ->
                onCancel()
                viewModel.showToast(err.message ?: localizedMsg(failErrRu, failErrEn))
            }
        }
    }

    private val exportBackupLauncher = registerJsonExportLauncher(
        successRu = "Резервная копия экспортирована",
        successEn = "Backup exported",
        onCancel = { clearPendingBackupState() },
        loadPayload = {
            val requireEncryption =
                viewModel.pendingBackupRequireEncryption || restoredPendingBackupRequireEncryption
            val pw = viewModel.pendingBackupPassword
            clearPendingBackupState()
            if (requireEncryption && pw.isNullOrEmpty()) {
                throw IllegalStateException(
                    localizedMsg(
                        "Пароль шифрования был сброшен системой. Повторите экспорт зашифрованной копии.",
                        "Backup encryption password was cleared by the system. Please retry encrypted export.",
                    ),
                )
            }
            viewModel.exportBackupJsonAsync(pw)
        },
    )

    private val importBackupLauncher = registerJsonImportLauncher(
        maxBytes = AppRepository.MAX_BACKUP_IMPORT_BYTES,
        limitLabel = "100 MiB",
        readErrRu = "Не удалось прочитать выбранный файл",
        readErrEn = "Could not read selected file",
        failErrRu = "Ошибка импорта",
        failErrEn = "Import failed",
        onCancel = { clearPendingBackupState() },
        onImport = {
            val passwordExpected = restoredPendingBackupImportPasswordExpected
            val pw = viewModel.pendingBackupPassword
            clearPendingBackupState()
            if (passwordExpected && pw.isNullOrEmpty()) {
                viewModel.showToast(
                    localizedMsg(
                        "Пароль резервной копии был сброшен системой. Повторите импорт.",
                        "Backup password was cleared by the system. Please retry import.",
                    ),
                )
            } else {
                viewModel.importBackupJson(it, pw)
            }
        },
    )

    private val importThemeFileLauncher = registerJsonImportLauncher(
        maxBytes = AppConstants.MAX_THEME_IMPORT_BYTES.toLong(),
        limitLabel = "256 KiB",
        readErrRu = "Не удалось прочитать файл темы",
        readErrEn = "Could not read theme file",
        failErrRu = "Ошибка импорта темы",
        failErrEn = "Theme import failed",
        onImport = { viewModel.importCustomThemeJson(it) },
    )

    private val exportThemeTemplateLauncher = registerJsonExportLauncher(
        successRu = "Шаблон темы сохранён",
        successEn = "Theme template saved",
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
            viewModel.showToast(
                localizedMsg(
                    "Файловый менеджер недоступен на этом устройстве",
                    "No file picker is available on this device",
                ),
            )
        }
    }

    private fun openExternalUrl(url: String) {
        val trimmed = url.trim()
        if (!SafeImageLoader.isValidHttpsExternalUrl(trimmed)) {
            viewModel.showToast(
                localizedMsg(
                    "Заблокирован небезопасный или некорректный URL",
                    "Blocked unsafe or invalid external URL",
                ),
            )
            return
        }
        runCatching {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)))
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
            val state by viewModel.uiState.collectAsStateWithLifecycle()
            QzyriumTheme(
                activeThemeId = state.settings.activeThemeId,
                preference = state.settings.theme,
                customThemes = state.customThemes,
                language = state.settings.language,
                useDynamicTheme = state.settings.useDynamicTheme,
            ) {
                AdaptiveQzyriumShell(
                    state = state,
                    viewModel = viewModel,
                    onToggleVpn = { toggleVpn(state.vpn.state) },
                    onSetTun = ::requestEnableTun,
                    onExportBackup = { password ->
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
                    },
                    onImportBackup = { password ->
                        viewModel.prepareBackupImport(password)
                        restoredPendingBackupRequireEncryption = false
                        restoredPendingBackupImportPasswordExpected = password.isNotEmpty()
                        launchDocumentAction(onFailure = ::clearPendingBackupState) {
                            importBackupLauncher.launch(arrayOf("application/json", "*/*"))
                        }
                    },
                    onImportThemeFile = {
                        launchDocumentAction { importThemeFileLauncher.launch(arrayOf("application/json", "*/*")) }
                    },
                    onExportThemeTemplate = {
                        launchDocumentAction { exportThemeTemplateLauncher.launch("qzyrium-theme-template.json") }
                    },
                    onPickBackgroundImage = {
                        launchDocumentAction { pickBackgroundImageLauncher.launch(arrayOf("image/*")) }
                    },
                    onDownloadAppUpdate = {
                        viewModel.downloadAndInstallAppUpdate()
                    },
                )
            }
        }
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
            viewModel.showToast(
                localizedMsg(
                    "Не удалось запустить VPN-сервис",
                    "Failed to start VPN service",
                ),
            )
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
            viewModel.showToast(
                localizedMsg(
                    "Системный диалог VPN недоступен на этом устройстве",
                    "System VPN permission dialog is unavailable on this device",
                ),
            )
        }
        return true
    }

    private fun startVpnWithPermissionCheck() {
        val state = viewModel.uiState.value
        if (state.activeProfile == null) {
            viewModel.selectDestination(NavDestination.PROFILES)
            viewModel.showToast(localizedMsg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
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
