package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import com.qzyrium.vpn.vpn.QzyriumVpnService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.UUID
import java.util.concurrent.atomic.AtomicLong
import com.qzyrium.vpn.R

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
        showToast(str(R.string.rules_editor_add_a_subscription_profile_first))
    }
}

internal fun QzyriumViewModel.performAddCustomRule(
    action: String,
    ruleType: String,
    payload: String,
    target: String,
): Boolean {
    if (_uiState.value.activeProfile == null) {
        showToast(str(R.string.rules_editor_add_a_subscription_profile_first))
        return false
    }
    val (valid, err) = NativeCore.safeValidateRule(ruleType, payload)
    if (!valid) {
        showToast(err ?: str(R.string.vm_rules_invalid_rule))
        return false
    }
    val pos = if (action.equals("append", ignoreCase = true) || action.equals("bottom", ignoreCase = true)) {
        "bottom"
    } else {
        "top"
    }
    val item = CustomRuleItem(
        id = UUID.randomUUID().toString(),
        type = ruleType.trim().uppercase(),
        payload = if (ruleType.equals("MATCH", ignoreCase = true)) "" else payload.trim(),
        proxy = target.trim(),
        position = pos,
        enabled = true,
    )
    return mutateActiveProfileRules { it + item }
}

internal fun QzyriumViewModel.performUpdateCustomRule(
    ruleId: String,
    ruleType: String,
    payload: String,
    target: String,
    position: String,
): Boolean {
    if (_uiState.value.activeProfile == null) {
        showToast(str(R.string.rules_editor_add_a_subscription_profile_first))
        return false
    }
    val (valid, err) = NativeCore.safeValidateRule(ruleType, payload)
    if (!valid) {
        showToast(err ?: str(R.string.vm_rules_invalid_rule))
        return false
    }
    val normalizedType = ruleType.trim().uppercase()
    val normalizedPayload = if (normalizedType == "MATCH") "" else payload.trim()
    val normalizedPos = if (position.equals("bottom", ignoreCase = true)) "bottom" else "top"
    return mutateActiveProfileRules { current ->
        current.map { item ->
            if (item.id == ruleId) {
                item.copy(
                    type = normalizedType,
                    payload = normalizedPayload,
                    proxy = target.trim(),
                    position = normalizedPos,
                    validationError = null,
                )
            } else {
                item
            }
        }
    }
}

private fun buildRuleLine(
    type: String,
    payload: String,
    proxy: String,
    additionalParams: List<String>,
): String {
    val parts = mutableListOf(type.trim().uppercase())
    if (payload.isNotBlank()) parts += payload.trim()
    parts += proxy.trim()
    additionalParams.map { it.trim() }.filter { it.isNotEmpty() }.forEach { parts += it }
    return parts.joinToString(",")
}

private fun canonicalRuleLine(raw: String): String =
    raw.split(",")
        .map { it.trim() }
        .filter { it.isNotEmpty() }
        .mapIndexed { idx, part -> if (idx == 0) part.uppercase() else part }
        .joinToString(",")

internal fun QzyriumViewModel.performToggleBaseRule(rule: VisualRuleItem) {
    val srcRule = rule.sourceRule?.takeIf { it.isNotBlank() } ?: return
    val srcOcc = rule.sourceOccurrence ?: 0
    val currentlyActive = !rule.isDeleted && rule.enabled
    val nextDeleted = currentlyActive
    mutateActiveProfileRules { current ->
        val existingIdx = current.indexOfFirst {
            it.sourceRule == srcRule && (it.sourceOccurrence ?: 0) == srcOcc
        }
        if (existingIdx >= 0) {
            val existing = current[existingIdx]
            val existingRendered = existing.replacementRule
                ?: buildRuleLine(existing.type, existing.payload, existing.proxy, existing.additionalParams)
            val matchesSource = canonicalRuleLine(existingRendered) == canonicalRuleLine(srcRule)
            // Only drop the override when restoring an unmodified base rule back to active.
            if (!nextDeleted && matchesSource) {
                current.filterIndexed { i, _ -> i != existingIdx }
            } else {
                current.mapIndexed { i, item ->
                    if (i == existingIdx) item.copy(isDeleted = nextDeleted, enabled = !nextDeleted) else item
                }
            }
        } else {
            val overrideItem = CustomRuleItem(
                id = UUID.randomUUID().toString(),
                type = rule.ruleType,
                payload = rule.payload,
                proxy = rule.proxy,
                position = rule.position ?: "top",
                sourceRule = srcRule,
                sourceOccurrence = srcOcc,
                isDeleted = nextDeleted,
                enabled = !nextDeleted,
                additionalParams = rule.additionalParams,
            )
            current + overrideItem
        }
    }
}

internal fun QzyriumViewModel.performOverrideBaseRule(
    rule: VisualRuleItem,
    newTarget: String,
    enabled: Boolean,
) {
    val srcRule = rule.sourceRule?.takeIf { it.isNotBlank() } ?: return
    val srcOcc = rule.sourceOccurrence ?: 0
    val cleanTarget = newTarget.trim().ifBlank { rule.proxy }
    val rendered = buildRuleLine(rule.ruleType, rule.payload, cleanTarget, rule.additionalParams)
    val replacementRule = rendered.takeIf { canonicalRuleLine(it) != canonicalRuleLine(srcRule) }
    mutateActiveProfileRules { current ->
        val existingIdx = current.indexOfFirst {
            it.sourceRule == srcRule && (it.sourceOccurrence ?: 0) == srcOcc
        }
        if (enabled && replacementRule == null) {
            if (existingIdx >= 0) current.filterIndexed { i, _ -> i != existingIdx } else current
        } else {
            val updatedOverride = CustomRuleItem(
                id = current.getOrNull(existingIdx)?.id ?: UUID.randomUUID().toString(),
                type = rule.ruleType,
                payload = rule.payload,
                proxy = cleanTarget,
                position = rule.position ?: "top",
                sourceRule = srcRule,
                sourceOccurrence = srcOcc,
                replacementRule = replacementRule,
                isDeleted = !enabled,
                enabled = enabled,
                additionalParams = rule.additionalParams,
            )
            if (existingIdx >= 0) {
                current.mapIndexed { i, item -> if (i == existingIdx) updatedOverride else item }
            } else {
                current + updatedOverride
            }
        }
    }
}

internal suspend fun QzyriumViewModel.performLoadMergedProfileRulesAsync(profileId: String): List<VisualRuleItem> =
    withContext(Dispatchers.IO) {
        val yaml = repository.readProfileYaml(profileId).orEmpty()
        if (yaml.isBlank()) return@withContext emptyList()
        val baseRules = NativeCore.safeParseBaseRulesFromYaml(yaml)
        val overrides = _uiState.value.profiles.firstOrNull { it.id == profileId }?.customRules.orEmpty()
        NativeCore.safeMergeRuleOverrides(baseRules, overrides) ?: run {
            // Kotlin fallback merge when libqzyrium_mobile.so predates mergeRuleOverrides
            val overrideBySource = overrides
                .filter { !it.sourceRule.isNullOrBlank() }
                .associateBy { it.sourceRule!! to (it.sourceOccurrence ?: 0) }
            baseRules.map { base ->
                val ov = overrideBySource[base.sourceRule to (base.sourceOccurrence ?: 0)]
                if (ov != null) {
                    base.copy(
                        id = ov.id,
                        proxy = ov.proxy,
                        isDeleted = ov.isDeleted,
                        enabled = ov.enabled,
                    )
                } else {
                    base
                }
            }
        }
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
    val counter = rulesSaveVersions.computeIfAbsent(profileId) { AtomicLong(0L) }
    val version = counter.incrementAndGet()
    viewModelScope.launch(Dispatchers.IO) {
        rulesPersistMutex.withLock {
            if (version != counter.get()) return@withLock
            val latestRules = _uiState.value.profiles
                .firstOrNull { it.id == profileId }
                ?.customRules
                ?: updated
            val (_, profiles) = kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) {
                repository.saveCustomRules(profileId, latestRules)
            }
            var appliedLatest = false
            _uiState.update { cur ->
                if (version != counter.get()) {
                    appliedLatest = false
                    return@update cur
                }
                appliedLatest = true
                // Merge persisted rules for this profile without overwriting activeProfileId or other profiles.
                val mergedProfiles = cur.profiles.map { p ->
                    if (p.id == profileId) {
                        profiles.firstOrNull { it.id == profileId } ?: p.copy(customRules = latestRules)
                    } else {
                        p
                    }
                }
                cur.copy(profiles = mergedProfiles)
            }
            if (appliedLatest && _uiState.value.vpn.state.isActive && _uiState.value.activeProfileId == profileId) {
                var reloadImmediately = false
                synchronized(rulesReloadLock) {
                    rulesReloadJob?.cancel()
                    if (viewModelScope.isActive) {
                        pendingRulesReloadProfileId = profileId
                        rulesReloadJob = viewModelScope.launch {
                            kotlinx.coroutines.delay(350L)
                            val shouldReload = synchronized(rulesReloadLock) {
                                val target = pendingRulesReloadProfileId
                                pendingRulesReloadProfileId = null
                                rulesReloadJob = null
                                target == profileId
                            }
                            if (shouldReload &&
                                _uiState.value.vpn.state.isActive &&
                                _uiState.value.activeProfileId == profileId
                            ) {
                                QzyriumVpnService.reloadVpn(getApplication())
                            }
                        }
                    } else {
                        rulesReloadJob = null
                        pendingRulesReloadProfileId = null
                        reloadImmediately = true
                    }
                }
                if (reloadImmediately) {
                    QzyriumVpnService.reloadVpn(getApplication())
                }
            }
        }
    }
}

internal fun QzyriumViewModel.performRefreshLiveRules() {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return
    liveRulesJob?.cancel()
    liveRulesJob = viewModelScope.launch {
        val rules = apiClient.getRules()
        if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            _liveRules.value = rules
        }
    }
}
