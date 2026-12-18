package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.vpn.QzyriumVpnService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import java.util.UUID

internal fun QzyriumViewModel.mutateActiveProfileRules(
    transform: (List<CustomRuleItem>) -> List<CustomRuleItem>,
): Boolean {
    var targetProfileId: String? = null
    var updatedRules: List<CustomRuleItem>? = null
    _uiState.update { cur ->
        val profile = cur.activeProfile ?: return@update cur
        val next = transform(profile.customRules)
        targetProfileId = profile.id
        updatedRules = next
        cur.copy(
            profiles = cur.profiles.map { p ->
                if (p.id == profile.id) p.copy(customRules = next) else p
            },
        )
    }
    val pid = targetProfileId ?: return false
    val rules = updatedRules ?: return false
    saveRulesAsync(pid, rules)
    return true
}

internal fun QzyriumViewModel.performToggleRulePreset(
    presetId: String,
    specs: List<Triple<String, String, String>>,
) {
    val ok = mutateActiveProfileRules { current ->
        val prefix = "preset:$presetId:"
        val currentlyActive = current.any { it.id.startsWith(prefix) && it.enabled }
        val withoutPreset = current.filterNot { it.id.startsWith(prefix) }
        if (currentlyActive) {
            withoutPreset
        } else {
            val newItems = specs.mapIndexed { idx, (type, payload, target) ->
                CustomRuleItem(
                    id = "$prefix$idx",
                    type = type,
                    payload = payload,
                    proxy = target,
                    position = "top",
                    enabled = true,
                )
            }
            newItems + withoutPreset
        }
    }
    if (!ok) {
        showToast(msg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
    }
}

internal fun QzyriumViewModel.performAddCustomRule(
    action: String,
    ruleType: String,
    payload: String,
    target: String,
): Boolean {
    if (_uiState.value.activeProfile == null) {
        showToast(msg("Сначала добавьте профиль подписки", "Add a subscription profile first"))
        return false
    }
    val (valid, err) = NativeCore.safeValidateRule(ruleType, payload)
    if (!valid) {
        showToast(err ?: msg("Некорректное правило", "Invalid rule"))
        return false
    }
    val item = CustomRuleItem(
        id = UUID.randomUUID().toString(),
        type = ruleType,
        payload = if (ruleType.equals("MATCH", ignoreCase = true)) "" else payload.trim(),
        proxy = target,
        position = if (action == "append") "bottom" else "top",
        enabled = true,
    )
    return mutateActiveProfileRules { it + item }
}

internal fun QzyriumViewModel.performToggleCustomRule(ruleId: String) {
    mutateActiveProfileRules { current ->
        current.map { if (it.id == ruleId) it.copy(enabled = !it.enabled) else it }
    }
}

internal fun QzyriumViewModel.performRemoveCustomRule(ruleId: String) {
    mutateActiveProfileRules { current ->
        current.filterNot { it.id == ruleId }
    }
}

internal fun QzyriumViewModel.saveRulesAsync(profileId: String, updated: List<CustomRuleItem>) {
    val version = rulesSaveVersion.incrementAndGet()
    viewModelScope.launch(Dispatchers.IO) {
        rulesPersistMutex.withLock {
            if (version != rulesSaveVersion.get()) return@withLock
            val latestRules = _uiState.value.profiles
                .firstOrNull { it.id == profileId }
                ?.customRules
                ?: updated
            val (activeId, profiles) = repository.saveCustomRules(profileId, latestRules)
            if (version == rulesSaveVersion.get()) {
                _uiState.update { it.copy(activeProfileId = activeId, profiles = profiles) }
                val activeVpn = _uiState.value.vpn.state == VpnConnectionState.CONNECTED ||
                    _uiState.value.vpn.state == VpnConnectionState.CONNECTING
                if (activeVpn) {
                    QzyriumVpnService.reloadVpn(getApplication())
                }
            }
        }
    }
}

internal fun QzyriumViewModel.performRefreshLiveRules() {
    viewModelScope.launch {
        val rules = apiClient.getRules()
        _uiState.update { it.copy(liveRules = rules) }
    }
}
