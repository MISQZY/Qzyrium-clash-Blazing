package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.vpn.QzyriumVpnService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString

internal fun QzyriumViewModel.performSelectProfile(profileId: String) {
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

internal fun QzyriumViewModel.performDeleteProfile(profileId: String) {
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

internal suspend fun QzyriumViewModel.performReadProfileYamlAsync(profileId: String): String =
    withContext(Dispatchers.IO) {
        repository.readProfileYaml(profileId).orEmpty()
    }

internal suspend fun QzyriumViewModel.performSaveProfileYamlChecked(
    profileId: String,
    yaml: String,
): String? = withContext(Dispatchers.IO) {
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

internal fun QzyriumViewModel.performImportSubscription(
    url: String,
    name: String?,
    sendHwid: Boolean,
) {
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

internal fun QzyriumViewModel.performImportLocalYaml(name: String, yaml: String) {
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

internal fun QzyriumViewModel.performRefreshProfile(profile: ProfileItem) {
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

internal fun QzyriumViewModel.performHandleDeepLink(rawUri: String) {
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

internal fun QzyriumViewModel.performStartTvWebImport() {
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

internal fun QzyriumViewModel.performStopTvWebImport() {
    _uiState.update { it.copy(tvImportUrl = null) }
    viewModelScope.launch(Dispatchers.IO) {
        tvServerMutex.withLock {
            val srv = tvServer
            tvServer = null
            srv?.stop()
        }
    }
}
