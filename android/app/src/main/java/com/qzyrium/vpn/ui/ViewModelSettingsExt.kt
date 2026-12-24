package com.qzyrium.vpn.ui

import com.qzyrium.vpn.NativeCore

import android.net.Uri
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.core.AppIconManager
import com.qzyrium.vpn.core.AppIconStyle
import com.qzyrium.vpn.core.BackgroundImageManager
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.core.GeoDatabaseUpdater
import com.qzyrium.vpn.core.NormalizedCropRect
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.isActive
import com.qzyrium.vpn.vpn.QzyriumAppWidgetProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import com.qzyrium.vpn.R

internal fun QzyriumViewModel.performSelectThemeId(themeId: String) {
    val customPack = _uiState.value.customThemes.firstOrNull { it.id == themeId }
    updateSettings {
        val pref = when {
            themeId.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
            themeId.equals("system", ignoreCase = true) -> ThemePreference.SYSTEM
            customPack?.mode.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
            else -> ThemePreference.DARK
        }
        it.copy(theme = pref, activeThemeId = themeId, useDynamicTheme = false)
    }
}

internal fun QzyriumViewModel.performSelectAppIcon(iconId: String) {
    val style = AppIconStyle.fromId(iconId)
    if (_uiState.value.settings.appIcon.equals(style.id, ignoreCase = true)) return
    viewModelScope.launch(Dispatchers.IO) {
        val ok = AppIconManager.applyIcon(getApplication(), style.id)
        if (ok) {
            updateSettings { it.copy(appIcon = style.id) }
            val iconLabel = str(style.labelRes)
            showToast(
                str(R.string.vm_settings_icon_changed_to_your_launcher_will, iconLabel),
            )
        } else {
            showToast(str(R.string.vm_settings_failed_to_change_app_icon))
        }
    }
}

internal fun QzyriumViewModel.performPrepareCustomBackground(uri: Uri) {
    if (_uiState.value.backgroundLoading) return
    _uiState.update { it.copy(backgroundLoading = true) }
    viewModelScope.launch {
        val result = BackgroundImageManager.prepareCropFromUri(getApplication(), uri)
        result.onSuccess { prepared ->
            _uiState.update {
                it.copy(
                    backgroundLoading = false,
                    pendingBackgroundCrop = prepared,
                )
            }
        }.onFailure { err ->
            _uiState.update { it.copy(backgroundLoading = false) }
            showToast(
                err.message ?: str(R.string.vm_settings_failed_to_load_selected_image),
            )
        }
    }
}

internal fun QzyriumViewModel.performApplyCustomBackgroundCrop(crop: NormalizedCropRect) {
    val pending = _uiState.value.pendingBackgroundCrop ?: return
    _uiState.update { it.copy(backgroundLoading = true, pendingBackgroundCrop = null) }
    viewModelScope.launch {
        val result = BackgroundImageManager.applyCropAndSave(
            context = getApplication(),
            sourceUri = pending.sourceUri,
            crop = crop,
        )
        result.onSuccess { savedPath ->
            updateSettings {
                it.copy(
                    customBackgroundPath = savedPath,
                    backgroundEnabled = true,
                )
            }
            _uiState.update { it.copy(backgroundLoading = false) }
            showToast(str(R.string.vm_settings_background_updated))
        }.onFailure { err ->
            _uiState.update { it.copy(backgroundLoading = false) }
            showToast(
                err.message ?: str(R.string.vm_settings_failed_to_save_background),
            )
        }
    }
}

internal fun QzyriumViewModel.performClearCustomBackground() {
    clearLiveBackgroundBlur()
    viewModelScope.launch(Dispatchers.IO) {
        BackgroundImageManager.deleteCustomBackgroundFiles(getApplication())
    }
    updateSettings { it.copy(customBackgroundPath = null) }
    showToast(str(R.string.vm_settings_custom_background_cleared))
}

internal fun QzyriumViewModel.performImportCustomThemeJson(rawJson: String) {
    viewModelScope.launch(Dispatchers.IO) {
        repository.importCustomThemeJson(rawJson).onSuccess { pack ->
            val all = repository.loadCustomThemes()
            _uiState.update { it.copy(customThemes = all) }
            selectThemeId(pack.id)
            showToast(str(R.string.vm_settings_theme_imported, pack.name))
        }.onFailure { err ->
            showToast(err.message ?: str(R.string.vm_settings_invalid_theme_json))
        }
    }
}

internal fun resolveSettingsAfterDeletingCustomTheme(
    settings: AppSettings,
    deletedThemeId: String,
): AppSettings {
    if (settings.activeThemeId != deletedThemeId) return settings
    // Preserve `useDynamicTheme` so deleting a dormant custom theme while Material You is active
    // does not unexpectedly disable Material You.
    return settings.copy(theme = ThemePreference.DARK, activeThemeId = "dark")
}

internal fun QzyriumViewModel.performDeleteCustomTheme(id: String) {
    viewModelScope.launch(Dispatchers.IO) {
        repository.deleteCustomTheme(id)
        val all = repository.loadCustomThemes()
        val resetActive = _uiState.value.settings.activeThemeId == id
        _uiState.update { it.copy(customThemes = all) }
        if (resetActive) {
            updateSettings { resolveSettingsAfterDeletingCustomTheme(it, id) }
        }
        showToast(str(R.string.vm_settings_theme_deleted))
    }
}

internal fun QzyriumViewModel.performUpdateNetworkPorts(
    mixedPort: Int,
    controllerPort: Int,
    delayUrl: String,
    userAgent: String,
    delayTimeoutMs: Int,
): Boolean {
    if (mixedPort !in 1024..65535 || controllerPort !in 1024..65535) {
        showToast(str(R.string.vm_settings_ports_must_be_between_1024_and))
        return false
    }
    if (mixedPort == controllerPort) {
        showToast(str(R.string.vm_settings_mixed_and_controller_ports_must_differ))
        return false
    }
    if (delayTimeoutMs !in 500..30_000) {
        showToast(
            str(R.string.vm_settings_delay_test_timeout_must_be_between),
        )
        return false
    }
    val trimmedDelayUrl = delayUrl.trim()
    if (trimmedDelayUrl.isNotEmpty()) {
        val parsed = trimmedDelayUrl.toHttpUrlOrNull()
        if (parsed == null || (parsed.scheme != "http" && parsed.scheme != "https")) {
            showToast(
                str(R.string.vm_settings_delay_test_url_must_be_a),
            )
            return false
        }
        if (parsed.username.isNotEmpty() || parsed.password.isNotEmpty()) {
            showToast(
                str(R.string.vm_settings_delay_test_url_must_not_contain),
            )
            return false
        }
        if (SafeImageLoader.isBlockedHostSyntax(parsed.host)) {
            showToast(
                str(R.string.vm_settings_delay_test_url_uses_a_blocked),
            )
            return false
        }
    }
    val trimmedUa = userAgent.trim()
    if (trimmedUa.isNotEmpty()) {
        val validAscii = trimmedUa.length <= 256 && trimmedUa.all { ch -> ch.code in 0x20..0x7E }
        if (!validAscii) {
            showToast(
                str(R.string.vm_settings_user_agent_must_contain_only_printable),
            )
            return false
        }
    }
    updateSettings(reloadVpn = true) {
        it.copy(
            mixedPort = mixedPort,
            controllerPort = controllerPort,
            delayTestUrl = trimmedDelayUrl.ifBlank { it.delayTestUrl },
            delayTestTimeoutMs = delayTimeoutMs,
            userAgent = trimmedUa.ifBlank { it.userAgent },
        )
    }
    showToast(str(R.string.vm_settings_network_settings_saved))
    return true
}

internal fun QzyriumViewModel.performSetGeoDownloadMirror(mirror: String): Boolean {
    val trimmed = mirror.trim()
    if (trimmed.isNotEmpty()) {
        val validated = GeoDatabaseUpdater.applyGeoMirror(GeoDatabaseKind.GEOIP.defaultUrl, trimmed)
        if (validated.isFailure) {
            showToast(
                str(R.string.vm_settings_geo_mirror_must_be_a_valid),
            )
            return false
        }
    }
    updateSettings { it.copy(geoDownloadMirror = trimmed) }
    showToast(
        if (trimmed.isEmpty()) {
            str(R.string.vm_settings_geo_mirror_cleared)
        } else {
            str(R.string.vm_settings_geo_mirror_saved)
        },
    )
    return true
}

internal suspend fun QzyriumViewModel.performExportBackupJsonAsync(password: String? = null): String =
    withContext(Dispatchers.IO) {
        repository.exportBackupJson(password)
    }

internal fun QzyriumViewModel.performImportBackupJson(raw: String, password: String? = null) {
    viewModelScope.launch(Dispatchers.IO) {
        settingsPersistMutex.withLock {
            profileMutationMutex.withLock {
                rulesPersistMutex.withLock {
                    repository.importBackupJson(raw, password).onSuccess { count ->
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
                        settingsCoalescer.markExternallyPersisted()
                        invalidateProfileYamlCache(clearGlobeSignature = true)
                        val (activeId, profiles) = repository.loadProfiles()
                        if (!_uiState.value.vpn.state.isActive) {
                            apiClient.port = settings.controllerPort
                        }
                        val restoredCtx = localizedContext(getApplication(), settings.language)
                        val restoredMsg = restoredCtx.resources.getQuantityString(
                            R.plurals.backup_restored_profiles,
                            count,
                            count,
                        )
                        clearLiveBackgroundBlur()
                        _uiState.update {
                            it.copy(
                                settings = settings,
                                customThemes = customThemes,
                                profiles = profiles,
                                activeProfileId = activeId,
                                toastMessage = restoredMsg,
                            )
                        }
                        reloadVpnOrRefreshOffline(stopIfNoActiveProfile = true, activeProfileId = activeId)
                        QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
                    }.onFailure { err ->
                        val isRu = _uiState.value.settings.language.startsWith("ru", ignoreCase = true)
                        val localized = err.message?.let { NativeCore.localizeCoreError(it, isRu) }
                        showToast(localized ?: str(R.string.vm_settings_backup_restore_failed))
                    }
                }
            }
        }
    }
}

internal fun QzyriumViewModel.performToggleSplitTunnelPackage(pkg: String) {
    updateSettings(
        reloadVpn = _uiState.value.settings.enableTun &&
            _uiState.value.settings.splitTunnelMode != com.qzyrium.vpn.data.SplitTunnelMode.DISABLED,
    ) { cur ->
        val next = if (pkg in cur.splitTunnelPackages) {
            cur.splitTunnelPackages - pkg
        } else {
            cur.splitTunnelPackages + pkg
        }
        cur.copy(splitTunnelPackages = next)
    }
}

internal fun QzyriumViewModel.performSetSplitTunnelPackages(packages: Set<String>) {
    val curSettings = _uiState.value.settings
    if (curSettings.splitTunnelPackages == packages) return
    updateSettings(
        reloadVpn = curSettings.enableTun &&
            curSettings.splitTunnelMode != com.qzyrium.vpn.data.SplitTunnelMode.DISABLED,
    ) { cur ->
        cur.copy(splitTunnelPackages = packages)
    }
}

internal fun QzyriumViewModel.performLoadInstalledApps() {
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

internal fun QzyriumViewModel.updateSettings(
    reloadVpn: Boolean = false,
    transform: (AppSettings) -> AppSettings,
) {
    var nextSettings: AppSettings? = null
    var changed = false
    _uiState.update { cur ->
        val updated = transform(cur.settings)
        if (updated == cur.settings) {
            changed = false
            nextSettings = null
            cur
        } else {
            changed = true
            nextSettings = updated
            cur.copy(settings = updated)
        }
    }
    if (!changed) return
    val toPersist = nextSettings ?: return
    if (!_uiState.value.vpn.state.isActive) {
        apiClient.port = toPersist.controllerPort
    }
    settingsCoalescer.enqueue(reloadVpn = reloadVpn)
}
