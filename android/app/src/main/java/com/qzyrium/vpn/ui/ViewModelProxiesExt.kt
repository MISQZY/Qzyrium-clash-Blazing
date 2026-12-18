package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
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
        viewModelScope.launch {
            val ok = apiClient.selectProxy(groupName, nodeName)
            if (ok) {
                apiClient.closeAllConnections()
                recomputeGlobeLocations()
            } else {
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
    }
}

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
            _uiState.update { cur ->
                val updatedNodes = cur.proxyNodes.toMutableMap()
                for ((nodeName, delay) in results) {
                    val existing = updatedNodes[nodeName] ?: ProxyNodeInfo(name = nodeName)
                    updatedNodes[nodeName] = existing.copy(delay = delay)
                }
                cur.copy(proxyNodes = updatedNodes)
            }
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
    val mode = _uiState.value.settings.mode
    val alreadyTesting = _uiState.value.testingGroups
    val visibleGroups = _uiState.value.proxyGroups.filter { g ->
        !g.hidden &&
            g.name !in alreadyTesting &&
            g.name != "DIRECT" &&
            g.name != "REJECT" &&
            (mode == RoutingMode.GLOBAL || g.name != "GLOBAL")
    }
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
            coroutineScope {
                visibleGroups.map { group ->
                    async {
                        gate.withPermit {
                            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                            val results = apiClient.testGroupDelay(group.name, st.delayTestUrl, st.delayTestTimeoutMs)
                            if (_uiState.value.vpn.state != VpnConnectionState.CONNECTED) return@withPermit
                            _uiState.update { cur ->
                                val updatedNodes = cur.proxyNodes.toMutableMap()
                                for ((nodeName, delay) in results) {
                                    val existing = updatedNodes[nodeName] ?: ProxyNodeInfo(name = nodeName)
                                    updatedNodes[nodeName] = existing.copy(delay = delay)
                                }
                                cur.copy(
                                    proxyNodes = updatedNodes,
                                    testingGroups = cur.testingGroups - group.name,
                                )
                            }
                        }
                    }
                }.awaitAll()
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
            _uiState.update { cur ->
                val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
                    ?: groups.firstOrNull()?.name
                cur.copy(proxyGroups = groups, proxyNodes = nodes, selectedGroupName = sel)
            }
            recomputeGlobeLocations()
        }
    }
}

internal fun QzyriumViewModel.performRefreshLiveProxies() {
    viewModelScope.launch {
        val (groups, nodes) = apiClient.getProxies()
        if (groups.isNotEmpty()) {
            _uiState.update { cur ->
                val sel = cur.selectedGroupName?.takeIf { name -> groups.any { it.name == name } }
                    ?: groups.firstOrNull()?.name
                cur.copy(proxyGroups = groups, proxyNodes = nodes, selectedGroupName = sel)
            }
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
                        nodes[name] = ProxyNodeInfo(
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
                    }
                }
                is JsonObject -> {
                    for ((name, el) in nodesEl) {
                        val o = el as? JsonObject ?: continue
                        nodes[name] = ProxyNodeInfo(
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
                    }
                }
                else -> Unit
            }

            if (isActive && _uiState.value.vpn.state != VpnConnectionState.CONNECTED) {
                _uiState.update { cur ->
                    val sel = cur.selectedGroupName?.takeIf { n -> groups.any { it.name == n } }
                        ?: groups.firstOrNull()?.name
                    cur.copy(proxyGroups = groups, proxyNodes = nodes.toMap(), selectedGroupName = sel)
                }
            }
        }
    }
}
