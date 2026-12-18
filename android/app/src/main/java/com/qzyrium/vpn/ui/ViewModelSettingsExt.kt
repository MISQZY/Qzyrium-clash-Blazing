package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.core.AppIconManager
import com.qzyrium.vpn.core.AppIconStyle
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.vpn.QzyriumVpnService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

internal fun QzyriumViewModel.performSelectThemeId(themeId: String) {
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

internal fun QzyriumViewModel.performSelectAppIcon(iconId: String) {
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

internal fun QzyriumViewModel.performImportCustomThemeJson(rawJson: String) {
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

internal fun QzyriumViewModel.performDeleteCustomTheme(id: String) {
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

internal fun QzyriumViewModel.performUpdateNetworkPorts(
    mixedPort: Int,
    controllerPort: Int,
    delayUrl: String,
    userAgent: String,
): Boolean {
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

internal suspend fun QzyriumViewModel.performExportBackupJsonAsync(): String =
    withContext(Dispatchers.IO) {
        repository.exportBackupJson()
    }

internal fun QzyriumViewModel.performImportBackupJson(raw: String) {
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

internal fun QzyriumViewModel.performDownloadGeodata(target: String) {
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

internal fun QzyriumViewModel.performToggleSplitTunnelPackage(pkg: String) {
    updateSettings(reloadVpn = true) { cur ->
        val next = if (pkg in cur.splitTunnelPackages) {
            cur.splitTunnelPackages - pkg
        } else {
            cur.splitTunnelPackages + pkg
        }
        cur.copy(splitTunnelPackages = next)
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
