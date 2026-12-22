package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.vpn.QzyriumAppWidgetProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString

internal fun QzyriumViewModel.performSelectProfile(profileId: String) {
    viewModelScope.launch(Dispatchers.IO) {
        profileMutationMutex.withLock {
            val (activeId, profiles) = repository.setActiveProfile(profileId)
            invalidateProfileYamlCache(clearGlobeSignature = true)
            _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
            QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
            reloadVpnOrRefreshOffline()
        }
    }
}

internal fun QzyriumViewModel.performDeleteProfile(profileId: String) {
    viewModelScope.launch(Dispatchers.IO) {
        profileMutationMutex.withLock {
            val wasActive = _uiState.value.activeProfile?.id == profileId
            val (activeId, profiles) = repository.deleteProfile(profileId)
            rulesSaveVersions.remove(profileId)
            invalidateProfileYamlCache(clearGlobeSignature = true)
            _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
            QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
            reloadVpnOrRefreshOffline(
                shouldReloadWhenActive = wasActive,
                stopIfNoActiveProfile = true,
                activeProfileId = activeId,
            )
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
        invalidateProfileYamlCache()
        val (activeId, profiles) = repository.loadProfiles()
        _uiState.update {
            it.copy(
                activeProfileId = activeId,
                profiles = profiles,
                toastMessage = msg("YAML профиля сохранён", "Profile YAML saved"),
            )
        }
        reloadVpnOrRefreshOffline(shouldReloadWhenActive = activeId == profileId)
        null
    } else {
        val rawErr = saved.exceptionOrNull()?.message
            ?: msg("Не удалось сохранить YAML", "Failed to save YAML")
        val localized = NativeCore.localizeCoreError(rawErr, isRu())
        showToast(localized)
        localized
    }
}

private fun QzyriumViewModel.runProfileImportOp(
    clearDeepLink: Boolean = false,
    clearGlobeSignature: Boolean = false,
    reloadActiveIfMatches: Boolean = false,
    failureFallbackMsg: () -> String,
    successMsg: (ProfileItem) -> String,
    operation: suspend () -> Result<ProfileItem>,
) {
    if (activeImportCount.incrementAndGet() == 1) {
        _uiState.update { it.copy(importingProfile = true) }
    }
    viewModelScope.launch {
        try {
            profileMutationMutex.withLock {
                operation().onSuccess { item ->
                    invalidateProfileYamlCache(clearGlobeSignature = clearGlobeSignature)
                    val (activeId, profiles) = withContext(Dispatchers.IO) { repository.loadProfiles() }
                    _uiState.update { cur ->
                        cur.copy(
                            activeProfileId = activeId,
                            profiles = profiles,
                            pendingDeepLinkUrl = if (clearDeepLink) null else cur.pendingDeepLinkUrl,
                            pendingDeepLinkName = if (clearDeepLink) null else cur.pendingDeepLinkName,
                            toastMessage = successMsg(item),
                        )
                    }
                    QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
                    if (reloadActiveIfMatches) {
                        reloadVpnOrRefreshOffline(shouldReloadWhenActive = activeId == item.id)
                    } else if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                        refreshOfflineProxies()
                    }
                }.onFailure { err ->
                    showToast(err.message ?: failureFallbackMsg())
                }
            }
        } finally {
            val remaining = activeImportCount.decrementAndGet().coerceAtLeast(0)
            if (remaining == 0) {
                _uiState.update { it.copy(importingProfile = false) }
            }
        }
    }
}

internal fun QzyriumViewModel.performImportSubscription(
    url: String,
    name: String?,
    sendHwid: Boolean,
    includeAutoGroup: Boolean? = null,
) = runProfileImportOp(
    clearDeepLink = true,
    failureFallbackMsg = { msg("Ошибка импорта", "Import failed") },
    successMsg = { item -> msg("Импортировано: ${item.name}", "Imported: ${item.name}") },
) {
    repository.importRemoteSubscription(
        url = url,
        customName = name,
        sendHwid = sendHwid,
        proxyPort = activeVpnMixedPort(),
        includeAutoGroup = includeAutoGroup,
    )
}

internal fun QzyriumViewModel.performImportLocalYaml(
    name: String,
    yaml: String,
    includeAutoGroup: Boolean? = null,
) = runProfileImportOp(
    clearDeepLink = true,
    failureFallbackMsg = { msg("Некорректная конфигурация", "Invalid configuration") },
    successMsg = { item -> msg("Добавлено: ${item.name}", "Added: ${item.name}") },
) {
    repository.importLocalYaml(name, yaml, includeAutoGroup = includeAutoGroup)
}

internal fun QzyriumViewModel.performRefreshProfile(profile: ProfileItem) {
    val url = profile.url ?: return
    runProfileImportOp(
        clearGlobeSignature = true,
        reloadActiveIfMatches = true,
        failureFallbackMsg = { msg("Ошибка обновления", "Update failed") },
        successMsg = { item -> msg("Обновлено: ${item.name}", "Updated: ${item.name}") },
    ) {
        repository.importRemoteSubscription(
            url = url,
            customName = profile.name,
            sendHwid = profile.sendHwid,
            existingId = profile.id,
            proxyPort = activeVpnMixedPort(),
        )
    }
}

internal suspend fun QzyriumViewModel.performUpdateProfileChecked(
    profileId: String,
    name: String,
    url: String?,
    updateIntervalHours: Int?,
    sendHwid: Boolean,
): String? = withContext(Dispatchers.IO) {
    val result = repository.updateProfile(
        profileId = profileId,
        name = name,
        url = url,
        updateIntervalHours = updateIntervalHours,
        sendHwid = sendHwid,
    )
    if (result.isSuccess) {
        val (activeId, profiles) = repository.loadProfiles()
        _uiState.update {
            it.copy(
                activeProfileId = activeId,
                profiles = profiles,
                toastMessage = msg("Профиль обновлён", "Profile updated"),
            )
        }
        QzyriumAppWidgetProvider.requestWidgetSync(getApplication())
        null
    } else {
        val rawErr = result.exceptionOrNull()?.message
            ?: msg("Не удалось обновить профиль", "Failed to update profile")
        val localized = NativeCore.localizeCoreError(rawErr, isRu())
        showToast(localized)
        localized
    }
}

internal fun QzyriumViewModel.maybeAutoUpdateStaleProfiles() {
    val state = _uiState.value
    if (!state.settings.autoUpdateProfiles) return
    if (!appInForeground) return
    if (autoUpdateRanThisForegroundSession || autoUpdateJob?.isActive == true) return

    val nowMs = System.currentTimeMillis()
    val stale = state.profiles.filter { profile ->
        val url = profile.url
        if (url.isNullOrBlank()) return@filter false
        val intervalHours = (profile.updateIntervalHours ?: 24).coerceAtLeast(1)
        val intervalMs = intervalHours * 3_600_000L
        (nowMs - profile.updatedAt) >= intervalMs
    }
    autoUpdateRanThisForegroundSession = true
    if (stale.isEmpty()) return

    autoUpdateJob = viewModelScope.launch(Dispatchers.IO) {
        var anyUpdated = false
        var activeProfileUpdated = false
        for (profile in stale) {
            if (!appInForeground) break
            val url = profile.url ?: continue
            val res = repository.importRemoteSubscription(
                url = url,
                customName = profile.name,
                sendHwid = profile.sendHwid,
                existingId = profile.id,
                proxyPort = activeVpnMixedPort(),
            )
            if (res.isSuccess) {
                anyUpdated = true
                if (_uiState.value.activeProfileId == profile.id) {
                    activeProfileUpdated = true
                }
            }
        }
        if (anyUpdated) {
            invalidateProfileYamlCache(clearGlobeSignature = activeProfileUpdated)
            val (activeId, profiles) = repository.loadProfiles()
            _uiState.update {
                it.copy(
                    activeProfileId = activeId,
                    profiles = profiles,
                )
            }
            if (activeProfileUpdated) {
                reloadVpnOrRefreshOffline(shouldReloadWhenActive = true)
            }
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
            var serverRef: TvWebImportServer? = null
            val server = TvWebImportServer(
                onImportUrl = { url, name ->
                    val trimmed = url.trim()
                    if (trimmed.startsWith("https://", ignoreCase = true)) {
                        importSubscription(trimmed, name, sendHwid = false)
                    } else {
                        // Support pasting vless://, ss://, trojan://, vmess:// share links in URL box
                        val defaultName = msg("Импорт с ТВ", "TV Import")
                        importLocalYaml(name?.ifBlank { defaultName } ?: defaultName, trimmed)
                    }
                },
                onImportYaml = { name, yaml ->
                    importLocalYaml(name, yaml)
                },
                isRu = ::isRu,
                onSessionEnded = {
                    if (tvServer === serverRef) {
                        tvServer = null
                    }
                    _uiState.update { it.copy(tvImportUrl = null) }
                },
            )
            serverRef = server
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
