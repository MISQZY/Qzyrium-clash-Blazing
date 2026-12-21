package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.VpnConnectionState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull

internal fun QzyriumViewModel.performSelectProxyNode(groupName: String, nodeName: String) {
    val group = _uiState.value.proxyGroups.firstOrNull { it.name == groupName }
    if (group != null && !group.type.equals("Selector", ignoreCase = true)) {
        showToast(
            msg(
                "Группа «$groupName» (${group.type}) выбирает узел автоматически",
                "Group \"$groupName\" (${group.type}) selects nodes automatically",
            ),
        )
        return
    }
    val previousNow = group?.now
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
                if (g.name == groupName) g.copy(now = nodeName) else g
            },
        )
    }
    if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
        recomputeGlobeLocations()
        lateinit var selectJob: Job
        selectJob = viewModelScope.launch {
            try {
                val ok = apiClient.selectProxy(groupName, nodeName)
                if (!isActive) return@launch
                if (ok) {
                    apiClient.closeAllConnections()
                    if (isActive) {
                        recomputeGlobeLocations()
                    }
                } else {
                    val stillCurrent = _uiState.value.proxyGroups
                        .firstOrNull { it.name == groupName }?.now == nodeName
                    if (stillCurrent) {
                        if (previousNow != null) {
                            updateSettings { cur ->
                                cur.copy(selectedGroupProxies = cur.selectedGroupProxies + (groupName to previousNow))
                            }
                        }
                        refreshLiveProxies()
                        showToast(
                            msg(
                                "Не удалось переключить узел в «$groupName»",
                                "Failed to switch node in \"$groupName\"",
                            ),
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

private const val DELAY_BATCH_COALESCE_MS = 150L

private fun QzyriumViewModel.applyProxyDelayResults(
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
            }
        }
        cur.copy(
            proxyNodes = updatedNodes,
            testingGroups = if (finishedGroups.isNotEmpty()) cur.testingGroups - finishedGroups else cur.testingGroups,
        )
    }
}

private fun QzyriumViewModel.applyLoadedProxies(
    groups: List<ProxyGroup>,
    nodes: Map<String, ProxyNodeInfo>,
) {
    _uiState.update { cur ->
        val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
            ?: groups.firstOrNull()?.name
        cur.copy(proxyGroups = groups, proxyNodes = nodes, selectedGroupName = sel)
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

internal fun QzyriumViewModel.performTestGroupDelays(groupName: String) {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
        showToast(msg("Подключите VPN для замера задержки", "Connect VPN to run latency tests"))
        return
    }
    if (groupName in _uiState.value.testingGroups) return
    viewModelScope.launch {
        _uiState.update { it.copy(testingGroups = it.testingGroups + groupName) }
        try {
            val st = _uiState.value.settings
            val results = apiClient.testGroupDelay(groupName, st.delayTestUrl, st.delayTestTimeoutMs)
            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@launch
            applyProxyDelayResults(results)
        } finally {
            _uiState.update { cur -> cur.copy(testingGroups = cur.testingGroups - groupName) }
        }
    }
}

internal fun QzyriumViewModel.performTestAllGroupsDelays() {
    if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
        showToast(msg("Подключите VPN для замера задержки", "Connect VPN to run latency tests"))
        return
    }
    if (_uiState.value.testingAllGroups) return
    val alreadyTesting = _uiState.value.testingGroups
    val visibleGroups = _uiState.value.visibleProxyGroups().filter { it.name !in alreadyTesting }
    if (visibleGroups.isEmpty()) return

    viewModelScope.launch {
        val allNames = visibleGroups.map { it.name }.toSet()
        _uiState.update {
            it.copy(
                testingAllGroups = true,
                testingGroups = it.testingGroups + allNames,
            )
        }
        try {
            val st = _uiState.value.settings
            val gate = Semaphore(3)
            val batchMutex = Mutex()
            val pendingResults = LinkedHashMap<String, Int>()
            val pendingFinished = LinkedHashSet<String>()
            var flushScheduled = false
            var flushJob: Job? = null

            suspend fun flushPending(fromScheduledFlush: Boolean = false) {
                val resultsSnapshot: Map<String, Int>
                val finishedSnapshot: Set<String>
                batchMutex.withLock {
                    if (fromScheduledFlush) flushScheduled = false
                    if (pendingResults.isEmpty() && pendingFinished.isEmpty()) return
                    resultsSnapshot = HashMap(pendingResults)
                    finishedSnapshot = HashSet(pendingFinished)
                    pendingResults.clear()
                    pendingFinished.clear()
                }
                if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                    applyProxyDelayResults(resultsSnapshot, finishedSnapshot)
                }
            }

            coroutineScope {
                visibleGroups.map { group ->
                    async {
                        gate.withPermit {
                            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                            val results = apiClient.testGroupDelay(group.name, st.delayTestUrl, st.delayTestTimeoutMs)
                            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                            batchMutex.withLock {
                                pendingResults.putAll(results)
                                pendingFinished.add(group.name)
                                if (!flushScheduled) {
                                    flushScheduled = true
                                    flushJob = this@coroutineScope.launch {
                                        delay(DELAY_BATCH_COALESCE_MS)
                                        flushPending(fromScheduledFlush = true)
                                    }
                                }
                            }
                        }
                    }
                }.awaitAll()
                flushJob?.cancel()
                flushPending()
            }
        } finally {
            _uiState.update { cur ->
                cur.copy(
                    testingAllGroups = false,
                    testingGroups = cur.testingGroups - allNames,
                )
            }
        }
    }
}

internal fun QzyriumViewModel.refreshLiveProxiesWithRetry() {
    viewModelScope.launch {
        var (groups, nodes) = apiClient.getProxies()
        if (groups.isEmpty() && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
            delay(1000L)
            val retry = apiClient.getProxies()
            groups = retry.first
            nodes = retry.second
        }
        if (groups.isNotEmpty()) {
            applyLoadedProxies(groups, nodes)
            recomputeGlobeLocations()
        }
    }
}

internal fun QzyriumViewModel.performRefreshLiveProxies() {
    viewModelScope.launch {
        val (groups, nodes) = apiClient.getProxies()
        if (groups.isNotEmpty()) {
            applyLoadedProxies(groups, nodes)
            if (_uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                recomputeGlobeLocations()
            }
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
        showToast(msg("Сначала подключите VPN", "Connect VPN first"))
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
    providersLoadJob = viewModelScope.launch {
        _uiState.update { it.copy(providersLoading = true) }
        try {
            val (proxyProviders, ruleProviders) = coroutineScope {
                val pDef = async { apiClient.getProxyProviders() }
                val rDef = async { apiClient.getRuleProviders() }
                pDef.await() to rDef.await()
            }
            if (isActive && _uiState.value.vpn.state == VpnConnectionState.CONNECTED) {
                _uiState.update {
                    it.copy(
                        proxyProviders = proxyProviders,
                        ruleProviders = ruleProviders,
                    )
                }
            }
        } finally {
            _uiState.update { it.copy(providersLoading = false) }
        }
    }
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
                showToast(msg("Не удалось обновить «$name»", "Failed to update \"$name\""))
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
    successToast = { msg("Провайдер «$name» обновлён", "Provider \"$name\" updated") },
    onRefreshed = { refreshLiveProxies() },
)

internal fun QzyriumViewModel.performRefreshRuleProvider(name: String) = refreshProvider(
    name = name,
    getUpdating = { it.updatingRuleProviders },
    withUpdating = { cur, set -> cur.copy(updatingRuleProviders = set) },
    refreshCall = { apiClient.refreshRuleProvider(name) },
    successToast = { msg("Провайдер правил «$name» обновлён", "Rule provider \"$name\" updated") },
    onRefreshed = { refreshLiveRules() },
)
