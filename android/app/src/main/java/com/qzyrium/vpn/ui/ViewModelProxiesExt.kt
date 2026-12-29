package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.VpnConnectionState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import com.qzyrium.vpn.R

internal fun QzyriumViewModel.performSelectProxyNode(groupName: String, nodeName: String) {
    val group = _uiState.value.proxyGroups.firstOrNull { it.name == groupName }
    if (group != null && !group.isManuallySelectable) {
        showToast(
            str(R.string.vm_proxies_group_selects_nodes_automatically, groupName, group.type),
        )
        return
    }
    val isOverride = group?.isManualOverrideType == true
    val previousNow = group?.now
    val previousFixed = group?.fixed
    val previousSetting = _uiState.value.settings.selectedGroupProxies[groupName]
    updateSettings { cur ->
        val trimmed = if (cur.selectedGroupProxies.size > 64) {
            cur.selectedGroupProxies.entries.toList().takeLast(63).associate { it.key to it.value }
        } else {
            cur.selectedGroupProxies
        }
        cur.copy(selectedGroupProxies = trimmed + (groupName to nodeName))
    }
    _uiState.update { st ->
        st.copy(
            proxyGroups = st.proxyGroups.map { g ->
                if (g.name == groupName) {
                    g.copy(now = nodeName, fixed = if (isOverride) nodeName else g.fixed)
                } else {
                    g
                }
            },
        )
    }
    if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
        globeUnchangedPolls.set(0)
        recomputeGlobeLocations()
        lateinit var selectJob: Job
        selectJob = viewModelScope.launch {
            try {
                val ok = apiClient.selectProxy(groupName, nodeName)
                if (!isActive) return@launch
                if (ok) {
                    apiClient.closeAllConnections()
                    if (isActive) {
                        if (isOverride) {
                            // Refresh live groups so Mihomo's actual `fixed`/`now` (e.g. if Fallback cleared a dead pin) is shown.
                            refreshLiveProxies()
                        } else {
                            recomputeGlobeLocations()
                        }
                    }
                } else {
                    val currentGroup = _uiState.value.proxyGroups.firstOrNull { it.name == groupName }
                    val stillCurrent = if (isOverride) {
                        currentGroup?.fixed == nodeName
                    } else {
                        currentGroup?.now == nodeName
                    }
                    if (stillCurrent) {
                        updateSettings { cur ->
                            val restored = if (previousSetting != null) {
                                cur.selectedGroupProxies + (groupName to previousSetting)
                            } else {
                                cur.selectedGroupProxies - groupName
                            }
                            cur.copy(selectedGroupProxies = restored)
                        }
                        if (previousNow != null) {
                            _uiState.update { st ->
                                st.copy(
                                    proxyGroups = st.proxyGroups.map { g ->
                                        if (g.name == groupName) {
                                            g.copy(now = previousNow, fixed = previousFixed)
                                        } else {
                                            g
                                        }
                                    },
                                )
                            }
                        }
                        refreshLiveProxies()
                        showToast(
                            str(R.string.vm_proxies_failed_to_switch_node_in, groupName),
                        )
                    }
                }
            } finally {
                proxySelectJobs.remove(groupName, selectJob)
            }
        }
        proxySelectJobs.put(groupName, selectJob)?.cancel()
    } else {
        proxySelectJobs.remove(groupName)?.cancel()
    }
}

internal fun QzyriumViewModel.performClearFixedProxy(groupName: String) {
    val group = _uiState.value.proxyGroups.firstOrNull { it.name == groupName } ?: return
    if (!group.isManualOverrideType || group.fixed.isNullOrBlank()) return
    val previousNow = group.now
    val previousFixed = group.fixed
    val previousSetting = _uiState.value.settings.selectedGroupProxies[groupName]
    val connected = _uiState.value.vpn.state == VpnConnectionState.CONNECTED

    updateSettings { cur ->
        cur.copy(selectedGroupProxies = cur.selectedGroupProxies - groupName)
    }
    _uiState.update { st ->
        st.copy(
            proxyGroups = st.proxyGroups.map { g ->
                if (g.name == groupName) {
                    val offlineNow = if (!connected) g.all.firstOrNull() ?: g.now else g.now
                    g.copy(now = offlineNow, fixed = null)
                } else {
                    g
                }
            },
        )
    }

    if (connected) {
        globeUnchangedPolls.set(0)
        lateinit var clearJob: Job
        clearJob = viewModelScope.launch {
            try {
                val ok = apiClient.clearFixedProxy(groupName)
                if (!isActive) return@launch
                if (ok) {
                    apiClient.closeAllConnections()
                    if (isActive) {
                        refreshLiveProxies()
                    }
                } else {
                    val stillCleared = _uiState.value.proxyGroups
                        .firstOrNull { it.name == groupName }?.fixed == null
                    if (stillCleared) {
                        if (previousSetting != null) {
                            updateSettings { cur ->
                                cur.copy(selectedGroupProxies = cur.selectedGroupProxies + (groupName to previousSetting))
                            }
                        }
                        _uiState.update { st ->
                            st.copy(
                                proxyGroups = st.proxyGroups.map { g ->
                                    if (g.name == groupName) {
                                        g.copy(now = previousNow, fixed = previousFixed)
                                    } else {
                                        g
                                    }
                                },
                            )
                        }
                        refreshLiveProxies()
                        showToast(
                            str(R.string.vm_proxies_failed_to_switch_node_in, groupName),
                        )
                    }
                }
            } finally {
                proxySelectJobs.remove(groupName, clearJob)
            }
        }
        proxySelectJobs.put(groupName, clearJob)?.cancel()
    } else {
        proxySelectJobs.remove(groupName)?.cancel()
    }
}

internal fun QzyriumViewModel.applyProxyDelayResults(
    results: Map<String, Int>,
    finishedGroups: Set<String> = emptySet(),
) {
    if (results.isEmpty() && finishedGroups.isEmpty()) return
    _uiState.update { cur ->
        val updatedNodes = if (results.isEmpty()) {
            cur.proxyNodes
        } else {
            cur.proxyNodes.toMutableMap().apply {
                for ((nodeName, delay) in results) {
                    val existing = this[nodeName] ?: ProxyNodeInfo(name = nodeName)
                    this[nodeName] = existing.copy(delay = delay)
                }
                // Propagate fresh positive leaf delays upward through multi-level nested groups
                // when Mihomo didn't return a positive delay directly for the enclosing group.
                val freshDelays = results.toMutableMap()
                repeat(cur.proxyGroups.size) {
                    var changed = false
                    for (group in cur.proxyGroups) {
                        val curNow = group.now
                        if (curNow.isBlank()) continue
                        val existingFresh = freshDelays[group.name]
                        if (existingFresh != null && existingFresh > 0) continue
                        val leafDelay = freshDelays[curNow] ?: continue
                        if (leafDelay > 0) {
                            val existingGroupNode = this[group.name] ?: ProxyNodeInfo(name = group.name, type = group.type)
                            this[group.name] = existingGroupNode.copy(delay = leafDelay)
                            freshDelays[group.name] = leafDelay
                            changed = true
                        }
                    }
                    if (!changed) return@apply
                }
            }
        }
        cur.copy(
            proxyNodes = updatedNodes,
            testingGroups = if (finishedGroups.isNotEmpty()) cur.testingGroups - finishedGroups else cur.testingGroups,
            manualDelayProbeCount = manualDelayProbeCount.get(),
        )
    }
    if (finishedGroups.isNotEmpty() || results.values.any { it > 0 }) {
        recomputeGlobeLocations()
    }
}

private fun QzyriumViewModel.applyLoadedProxies(
    groups: List<ProxyGroup>,
    nodes: Map<String, ProxyNodeInfo>,
    preservePositiveDelays: Boolean = false,
) {
    _uiState.update { cur ->
        val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
            ?: groups.firstOrNull()?.name
        val finalNodes = if (preservePositiveDelays && cur.proxyNodes.isNotEmpty()) {
            nodes.mapValues { (name, incoming) ->
                val existingDelay = cur.proxyNodes[name]?.delay ?: 0
                val incomingDelay = incoming.delay ?: 0
                if (existingDelay > 0 && incomingDelay <= 0) {
                    incoming.copy(delay = existingDelay)
                } else {
                    incoming
                }
            }
        } else {
            nodes
        }
        cur.copy(proxyGroups = groups, proxyNodes = finalNodes, selectedGroupName = sel)
    }
}

private fun parseProxyNodeJson(name: String, o: JsonObject): ProxyNodeInfo = ProxyNodeInfo(
    name = name,
    type = (o["node_type"] as? JsonPrimitive)?.contentOrNull
        ?: (o["type"] as? JsonPrimitive)?.contentOrNull
        ?: "",
    udp = (o["udp"] as? JsonPrimitive)?.booleanOrNull ?: false,
    delay = (o["delay"] as? JsonPrimitive)?.intOrNull,
    icon = (o["icon"] as? JsonPrimitive)?.contentOrNull
        ?.trim()
        ?.takeIf { it.isNotEmpty() },
)

internal fun QzyriumViewModel.performCancelAllDelayTests() {
    allGroupsDelayJob?.cancel()
    allGroupsDelayJob = null
    val activeJobs = groupDelayJobs.values.toList()
    groupDelayJobs.clear()
    for (job in activeJobs) {
        job.cancel()
    }
    _uiState.update { cur ->
        if (!cur.testingAllGroups && cur.testingGroups.isEmpty()) {
            cur
        } else {
            cur.copy(testingAllGroups = false, testingGroups = emptySet())
        }
    }
}

internal fun QzyriumViewModel.performTestGroupDelays(groupName: String) {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
        showToast(str(R.string.vm_proxies_connect_vpn_to_run_latency_tests))
        return
    }
    // Tapping a spinning group button cancels its in-flight latency test.
    groupDelayJobs[groupName]?.let { existing ->
        if (existing.isActive) {
            existing.cancel()
            return
        }
    }
    val snapshotState = _uiState.value
    if (groupName in snapshotState.testingGroups) return
    val targetGroup = snapshotState.proxyGroups.firstOrNull { it.name == groupName } ?: return
    val allByName = snapshotState.proxyGroups.associateBy { it.name }
    val settings = snapshotState.settings
    val (probes, requirements) = ProxyDelayTestPlanner.planForGroups(
        targetGroups = listOf(targetGroup),
        allGroupsByName = allByName,
        defaultTestUrl = settings.delayTestUrl,
        timeoutMs = settings.delayTestTimeoutMs,
    )

    lateinit var job: Job
    job = viewModelScope.launch(start = CoroutineStart.LAZY) {
        _uiState.update { it.copy(testingGroups = it.testingGroups + groupName) }
        try {
            proxyDelayRunner.runProbes(
                uniqueProbes = probes,
                groupRequirements = requirements,
                isStillConnected = { _uiState.value.vpn.state == VpnConnectionState.CONNECTED },
                probe = { key ->
                    manualDelayProbeCount.incrementAndGet()
                    apiClient.testNodeDelay(
                        node = key.nodeName,
                        testUrl = key.testUrl,
                        timeoutMs = key.timeoutMs,
                        expectedStatus = key.expectedStatus,
                    )
                },
                onBatch = { results, finishedGroups ->
                    if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                        applyProxyDelayResults(results, finishedGroups)
                    }
                },
            )
            if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                refreshLiveProxies()
            }
        } catch (e: CancellationException) {
            throw e
        } finally {
            groupDelayJobs.remove(groupName, job)
            _uiState.update { cur -> cur.copy(testingGroups = cur.testingGroups - groupName) }
        }
    }
    groupDelayJobs.put(groupName, job)?.cancel()
    job.start()
}

internal fun QzyriumViewModel.performTestAllGroupsDelays() {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
        showToast(str(R.string.vm_proxies_connect_vpn_to_run_latency_tests))
        return
    }
    // Tapping the active "Testing..." button cancels the running mass latency test.
    if (allGroupsDelayJob?.isActive == true || _uiState.value.testingAllGroups) {
        allGroupsDelayJob?.cancel()
        allGroupsDelayJob = null
        return
    }
    val snapshotState = _uiState.value
    val alreadyTesting = snapshotState.testingGroups
    val visibleGroups = snapshotState.visibleProxyGroups().filter { it.name !in alreadyTesting }
    if (visibleGroups.isEmpty()) return

    val allByName = snapshotState.proxyGroups.associateBy { it.name }
    val settings = snapshotState.settings
    val allNames = visibleGroups.map { it.name }.toSet()
    val (probes, requirements) = ProxyDelayTestPlanner.planForGroups(
        targetGroups = visibleGroups,
        allGroupsByName = allByName,
        defaultTestUrl = settings.delayTestUrl,
        timeoutMs = settings.delayTestTimeoutMs,
    )

    lateinit var job: Job
    job = viewModelScope.launch(start = CoroutineStart.LAZY) {
        _uiState.update {
            it.copy(
                testingAllGroups = true,
                testingGroups = it.testingGroups + allNames,
            )
        }
        try {
            proxyDelayRunner.runProbes(
                uniqueProbes = probes,
                groupRequirements = requirements,
                isStillConnected = { _uiState.value.vpn.state == VpnConnectionState.CONNECTED },
                probe = { key ->
                    manualDelayProbeCount.incrementAndGet()
                    apiClient.testNodeDelay(
                        node = key.nodeName,
                        testUrl = key.testUrl,
                        timeoutMs = key.timeoutMs,
                        expectedStatus = key.expectedStatus,
                    )
                },
                onBatch = { results, finishedGroups ->
                    if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                        applyProxyDelayResults(results, finishedGroups)
                    }
                },
            )
            if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                refreshLiveProxies()
            }
        } catch (e: CancellationException) {
            throw e
        } finally {
            if (allGroupsDelayJob === job) {
                allGroupsDelayJob = null
            }
            _uiState.update { cur ->
                cur.copy(
                    testingAllGroups = false,
                    testingGroups = cur.testingGroups - allNames,
                    manualDelayProbeCount = manualDelayProbeCount.get(),
                )
            }
        }
    }
    allGroupsDelayJob = job
    job.start()
}

internal fun QzyriumViewModel.refreshLiveProxiesWithRetry() {
    liveProxiesJob?.cancel()
    liveProxiesJob = viewModelScope.launch {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
        var (groups, nodes) = apiClient.getProxies()
        if (groups.isEmpty() && isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            delay(1000L)
            if (!isActive || _uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
            val retry = apiClient.getProxies()
            groups = retry.first
            nodes = retry.second
        }
        if (groups.isNotEmpty() && isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            applyLoadedProxies(groups, nodes, preservePositiveDelays = true)
            recomputeGlobeLocations()
        }
    }
}

internal fun QzyriumViewModel.performRefreshLiveProxies() {
    liveProxiesJob?.cancel()
    liveProxiesJob = viewModelScope.launch {
        if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
        val (groups, nodes) = apiClient.getProxies()
        if (groups.isNotEmpty() && isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            applyLoadedProxies(groups, nodes, preservePositiveDelays = true)
            recomputeGlobeLocations()
        }
    }
}

internal fun QzyriumViewModel.refreshOfflineProxies() {
    offlineProxiesJob?.cancel()
    offlineProxiesJob = viewModelScope.launch(Dispatchers.IO) {
        val activePair = repository.getActiveProfileWithYaml() ?: run {
            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                _uiState.update { it.copy(proxyGroups = emptyList(), proxyNodes = emptyMap()) }
            }
            return@launch
        }
        val selectedJson = json.encodeToString(
            kotlinx.serialization.serializer<Map<String, String>>(),
            _uiState.value.settings.selectedGroupProxies,
        )
        val raw = NativeCore.safeParseOfflineProxies(
            profileYaml = activePair.second,
            runDir = repository.runDir.absolutePath,
            selectedJson = selectedJson,
        ) ?: return@launch
        if (!isActive || _uiState.value.vpn.state == VpnConnectionState.CONNECTED) return@launch
        runCatching {
            val root = json.decodeFromString<JsonObject>(raw)
            val groups = (root["groups"] as? JsonArray)?.mapNotNull { el ->
                val o = el as? JsonObject ?: return@mapNotNull null
                val name = (o["name"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
                if (name.isEmpty()) return@mapNotNull null
                ProxyGroup(
                    name = name,
                    type = (o["group_type"] as? JsonPrimitive)?.contentOrNull
                        ?: (o["type"] as? JsonPrimitive)?.contentOrNull
                        ?: "Selector",
                    now = (o["now"] as? JsonPrimitive)?.contentOrNull.orEmpty(),
                    fixed = (o["fixed"] as? JsonPrimitive)?.contentOrNull
                        ?.trim()
                        ?.takeIf { it.isNotEmpty() },
                    all = (o["all"] as? JsonArray)
                        ?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
                        ?.distinct()
                        ?: emptyList(),
                    icon = (o["icon"] as? JsonPrimitive)?.contentOrNull
                        ?.trim()
                        ?.takeIf { it.isNotEmpty() },
                    hidden = (o["hidden"] as? JsonPrimitive)?.booleanOrNull ?: false,
                )
            }?.distinctBy { it.name } ?: emptyList()

            val nodes = mutableMapOf<String, ProxyNodeInfo>()
            when (val nodesEl = root["nodes"]) {
                is JsonArray -> {
                    for (el in nodesEl) {
                        val o = el as? JsonObject ?: continue
                        val name = (o["name"] as? JsonPrimitive)?.contentOrNull ?: continue
                        nodes[name] = parseProxyNodeJson(name, o)
                    }
                }
                is JsonObject -> {
                    for ((name, el) in nodesEl) {
                        val o = el as? JsonObject ?: continue
                        nodes[name] = parseProxyNodeJson(name, o)
                    }
                }
                else -> Unit
            }

            if (isActive && _uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                applyLoadedProxies(groups, nodes.toMap())
            }
        }
    }
}

internal fun QzyriumViewModel.performOpenProvidersModal() {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
        showToast(str(R.string.vm_proxies_connect_vpn_first))
        return
    }
    _uiState.update { it.copy(providersModalOpen = true) }
    performRefreshProvidersList()
}

internal fun QzyriumViewModel.performCloseProvidersModal() {
    providersLoadJob?.cancel()
    providersLoadJob = null
    _uiState.update { it.copy(providersModalOpen = false, providersLoading = false) }
}

internal fun QzyriumViewModel.performRefreshProvidersList() {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return
    providersLoadJob?.cancel()
    lateinit var currentJob: Job
    currentJob = viewModelScope.launch {
        _uiState.update { it.copy(providersLoading = true) }
        try {
            val (proxyProviders, ruleProviders) = coroutineScope {
                val pDef = async { apiClient.getProxyProviders() }
                val rDef = async { apiClient.getRuleProviders() }
                pDef.await() to rDef.await()
            }
            if (isActive &&
                providersLoadJob === currentJob &&
                _uiState.value.vpn.state == VpnConnectionState.CONNECTED
            ) {
                _uiState.update {
                    it.copy(
                        proxyProviders = proxyProviders,
                        ruleProviders = ruleProviders,
                    )
                }
            }
        } finally {
            if (providersLoadJob === currentJob) {
                providersLoadJob = null
                _uiState.update { it.copy(providersLoading = false) }
            }
        }
    }
    providersLoadJob = currentJob
}

private fun QzyriumViewModel.refreshProvider(
    name: String,
    getUpdating: (QzyriumUiState) -> Set<String>,
    withUpdating: (QzyriumUiState, Set<String>) -> QzyriumUiState,
    refreshCall: suspend () -> Boolean,
    successToast: () -> String,
    onRefreshed: () -> Unit,
) {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return
    var acquired = false
    _uiState.update { cur ->
        val updating = getUpdating(cur)
        if (name in updating) {
            acquired = false
            cur
        } else {
            acquired = true
            withUpdating(cur, updating + name)
        }
    }
    if (!acquired) return

    viewModelScope.launch {
        try {
            if (refreshCall()) {
                showToast(successToast())
                performRefreshProvidersList()
                onRefreshed()
            } else {
                showToast(str(R.string.vm_proxies_failed_to_update, name))
            }
        } finally {
            _uiState.update { cur -> withUpdating(cur, getUpdating(cur) - name) }
        }
    }
}

internal fun QzyriumViewModel.performRefreshProxyProvider(name: String) = refreshProvider(
    name = name,
    getUpdating = { it.updatingProxyProviders },
    withUpdating = { cur, set -> cur.copy(updatingProxyProviders = set) },
    refreshCall = { apiClient.refreshProxyProvider(name) },
    successToast = { str(R.string.vm_proxies_provider_updated, name) },
    onRefreshed = { refreshLiveProxies() },
)

internal fun QzyriumViewModel.performRefreshRuleProvider(name: String) = refreshProvider(
    name = name,
    getUpdating = { it.updatingRuleProviders },
    withUpdating = { cur, set -> cur.copy(updatingRuleProviders = set) },
    refreshCall = { apiClient.refreshRuleProvider(name) },
    successToast = { str(R.string.vm_proxies_rule_provider_updated, name) },
    onRefreshed = { refreshLiveRules() },
)
