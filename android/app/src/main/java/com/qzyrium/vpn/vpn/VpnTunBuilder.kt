package com.qzyrium.vpn.vpn

import android.app.PendingIntent
import android.net.ConnectivityManager
import android.net.IpPrefix
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.SplitTunnelMode
import java.net.InetAddress

internal data class TunAppFilterPlan(
    val allowPackages: List<String> = emptyList(),
    val disallowPackages: List<String> = emptyList(),
)

/**
 * Configures [VpnService.Builder] for Qzyrium's TUN interface, IPv4/IPv6 routes,
 * LAN/multicast exclusions, metered inheritance, and per-app split tunneling.
 */
internal object VpnTunBuilder {
    internal fun resolveAppFilterPlan(
        packageName: String,
        splitTunnelMode: SplitTunnelMode,
        splitTunnelPackages: Set<String>,
        excludeSelf: Boolean,
    ): TunAppFilterPlan {
        return when (splitTunnelMode) {
            SplitTunnelMode.PROXY_ONLY_SELECTED -> {
                val targets = splitTunnelPackages.filter { it != packageName }
                if (targets.isNotEmpty()) {
                    TunAppFilterPlan(
                        allowPackages = if (excludeSelf) targets else targets + packageName,
                    )
                } else {
                    TunAppFilterPlan(
                        disallowPackages = if (excludeSelf) listOf(packageName) else emptyList(),
                    )
                }
            }
            SplitTunnelMode.BYPASS_SELECTED -> {
                val others = splitTunnelPackages.filter { it != packageName }
                TunAppFilterPlan(
                    disallowPackages = if (excludeSelf) listOf(packageName) + others else others,
                )
            }
            SplitTunnelMode.DISABLED -> {
                TunAppFilterPlan(
                    disallowPackages = if (excludeSelf) listOf(packageName) else emptyList(),
                )
            }
        }
    }

    fun configure(
        builder: VpnService.Builder,
        packageName: String,
        settings: AppSettings,
        excludeSelf: Boolean = true,
        configureIntent: PendingIntent? = null,
    ) {
        builder
            .setSession("Qzyrium Clash")
            .setMtu(AppConstants.TUN_MTU)
            .addAddress(AppConstants.TUN_IPV4_ADDRESS, 15)
            .addDnsServer(AppConstants.TUN_IPV4_DNS)
            .addRoute("0.0.0.0", 0)

        if (configureIntent != null) {
            builder.setConfigureIntent(configureIntent)
        }

        if (settings.ipv6) {
            builder.addAddress(AppConstants.TUN_IPV6_ADDRESS, 126)
            builder.addRoute("::", 0)
        }
        // When IPv6 is disabled, omit IPv6 address/route and do not call allowFamily(AF_INET6).
        // Android's VpnService natively blocks IPv6 with immediate ENETUNREACH (zero IPv6 leak,
        // zero AAAA queries, zero SYN retransmission storms against a TUN blackhole).

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // Keep multicast, broadcast, and link-local discovery traffic (mDNS/SSDP/IGMP)
            // out of tun0 so LAN chatter never wakes hev-socks5-tunnel + Mihomo in the background.
            val excludeCidrs = mutableListOf(
                "169.254.0.0" to 16,
                "224.0.0.0" to 4,
                "240.0.0.0" to 4,
                "255.255.255.255" to 32,
            )
            if (settings.ipv6) {
                excludeCidrs.add("fe80::" to 10)
                excludeCidrs.add("ff00::" to 8)
            }
            for ((addr, prefix) in excludeCidrs) {
                runCatching {
                    builder.excludeRoute(IpPrefix(InetAddress.getByName(addr), prefix))
                }
            }
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            // Passing false lets Android dynamically inherit the metered state from the active
            // underlying network reported via setUnderlyingNetworks() across Wi-Fi <-> 5G handoffs.
            builder.setMetered(false)
        }

        // VpnService.Builder forbids mixing addAllowedApplication and addDisallowedApplication.
        val filterPlan = resolveAppFilterPlan(
            packageName = packageName,
            splitTunnelMode = settings.splitTunnelMode,
            splitTunnelPackages = settings.splitTunnelPackages,
            excludeSelf = excludeSelf,
        )
        if (settings.splitTunnelMode == SplitTunnelMode.PROXY_ONLY_SELECTED && filterPlan.allowPackages.isNotEmpty()) {
            var addedExternalCount = 0
            for (pkg in filterPlan.allowPackages) {
                if (pkg == packageName) continue
                if (runCatching { builder.addAllowedApplication(pkg) }.isSuccess) {
                    addedExternalCount++
                }
            }
            if (addedExternalCount > 0) {
                if (!excludeSelf) {
                    // Required so libmihomo.so's non-protected mixed/system TCP listener SYN-ACKs
                    // route back into tun0 while protected outbound sockets bypass via VpnService.protect().
                    runCatching { builder.addAllowedApplication(packageName) }
                }
            } else {
                // Fail closed instead of silently tunneling all device apps when none of the
                // selected split-tunnel packages are installed or allowed.
                error("None of the selected split-tunnel applications are available")
            }
        } else {
            for (pkg in filterPlan.disallowPackages) {
                runCatching { builder.addDisallowedApplication(pkg) }
            }
        }
    }
}

/**
 * Pure-Kotlin priority tracker that short-circuits unchanged `(isValid, priority)` capability
 * updates so Wi-Fi RSSI / link-speed jitter causes zero map rescans or `setUnderlyingNetworks` calls.
 */
internal class UnderlyingNetworkTracker<K> {
    data class NetworkSelectionDecision<K>(
        val selectionChanged: Boolean,
        val best: K?,
        val switchedOrRecovered: Boolean,
    )

    private val networkPriorities = LinkedHashMap<K, Int>()
    private var lastSelected: K? = null
    private var lastActiveNonNull: K? = null

    fun onAvailable(network: K, priority: Int): NetworkSelectionDecision<K> {
        if (networkPriorities[network] == priority) {
            return NetworkSelectionDecision(
                selectionChanged = false,
                best = lastSelected,
                switchedOrRecovered = false,
            )
        }
        networkPriorities[network] = priority
        return recompute()
    }

    fun onCapabilitiesChanged(network: K, isValid: Boolean, priority: Int): NetworkSelectionDecision<K> {
        if (!isValid) {
            if (networkPriorities.remove(network) == null) {
                return NetworkSelectionDecision(
                    selectionChanged = false,
                    best = lastSelected,
                    switchedOrRecovered = false,
                )
            }
            return recompute()
        }
        if (networkPriorities[network] == priority) {
            return NetworkSelectionDecision(
                selectionChanged = false,
                best = lastSelected,
                switchedOrRecovered = false,
            )
        }
        networkPriorities[network] = priority
        return recompute()
    }

    fun onLost(network: K): NetworkSelectionDecision<K> {
        if (networkPriorities.remove(network) == null) {
            return NetworkSelectionDecision(
                selectionChanged = false,
                best = lastSelected,
                switchedOrRecovered = false,
            )
        }
        return recompute()
    }

    fun clear() {
        networkPriorities.clear()
        lastSelected = null
        lastActiveNonNull = null
    }

    private fun recompute(): NetworkSelectionDecision<K> {
        val best = networkPriorities.entries
            .maxByOrNull { it.value }
            ?.key
        val prev = lastSelected
        val prevNonNull = lastActiveNonNull
        if (best == prev) {
            return NetworkSelectionDecision(
                selectionChanged = false,
                best = best,
                switchedOrRecovered = false,
            )
        }
        lastSelected = best
        if (best != null) {
            lastActiveNonNull = best
        }
        val switchedOrRecovered = best != null && (prevNonNull != null && (prev == null || prevNonNull != best))
        return NetworkSelectionDecision(
            selectionChanged = true,
            best = best,
            switchedOrRecovered = switchedOrRecovered,
        )
    }
}

/**
 * Tracks active non-VPN physical networks so Android's [VpnService.setUnderlyingNetworks]
 * seamlessly handles Wi-Fi <-> Cellular handoffs and closes stale Mihomo sockets on switch/recovery.
 */
internal class UnderlyingNetworkMonitor(
    private val service: VpnService,
    private val isConnected: () -> Boolean,
    private val onNetworkSwitchedOrRecovered: () -> Unit,
) {
    @Volatile
    var isRegistered: Boolean = false
        private set

    private val networkLock = Any()
    private val tracker = UnderlyingNetworkTracker<Network>()

    private fun networkPriority(caps: NetworkCapabilities): Int {
        val validatedBonus = if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) 100 else 0
        val transportScore = when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 30
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 20
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 10
            else -> 1
        }
        return validatedBonus + transportScore
    }

    private fun applyDecision(
        decision: UnderlyingNetworkTracker.NetworkSelectionDecision<Network>,
        closeStaleOnSwitch: Boolean,
    ) {
        if (!decision.selectionChanged) return
        val shouldNotify = synchronized(networkLock) {
            if (!isRegistered) return
            val best = decision.best
            runCatching {
                service.setUnderlyingNetworks(if (best != null) arrayOf(best) else emptyArray())
            }
            closeStaleOnSwitch && decision.switchedOrRecovered && isConnected()
        }
        if (shouldNotify) {
            onNetworkSwitchedOrRecovered()
        }
    }

    private val underlyingNetworkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            val cm = service.getSystemService(ConnectivityManager::class.java)
            val caps = cm?.getNetworkCapabilities(network) ?: return
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) return
            val decision = synchronized(networkLock) {
                if (!isRegistered) return
                tracker.onAvailable(network, networkPriority(caps))
            }
            applyDecision(decision, closeStaleOnSwitch = true)
        }

        override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
            val isValid = networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            val priority = if (isValid) networkPriority(networkCapabilities) else 0
            val decision = synchronized(networkLock) {
                if (!isRegistered) return
                tracker.onCapabilitiesChanged(network, isValid, priority)
            }
            applyDecision(decision, closeStaleOnSwitch = true)
        }

        override fun onLost(network: Network) {
            val decision = synchronized(networkLock) {
                if (!isRegistered) return
                tracker.onLost(network)
            }
            applyDecision(decision, closeStaleOnSwitch = true)
        }
    }

    fun register() {
        val cm = service.getSystemService(ConnectivityManager::class.java) ?: return
        synchronized(networkLock) {
            if (isRegistered) return
        }
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .build()
        runCatching {
            cm.registerNetworkCallback(req, underlyingNetworkCallback)
            val decision = synchronized(networkLock) {
                isRegistered = true
                val active = cm.activeNetwork
                val caps = active?.let { cm.getNetworkCapabilities(it) }
                if (active != null && caps != null && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) {
                    tracker.onAvailable(active, networkPriority(caps))
                } else {
                    UnderlyingNetworkTracker.NetworkSelectionDecision<Network>(
                        selectionChanged = false,
                        best = null,
                        switchedOrRecovered = false,
                    )
                }
            }
            applyDecision(decision, closeStaleOnSwitch = false)
        }
    }

    fun unregister() {
        val cm = service.getSystemService(ConnectivityManager::class.java)
        val wasRegistered = synchronized(networkLock) {
            if (!isRegistered) return
            isRegistered = false
            tracker.clear()
            runCatching { service.setUnderlyingNetworks(null) }
            true
        }
        if (wasRegistered) {
            runCatching { cm?.unregisterNetworkCallback(underlyingNetworkCallback) }
        }
    }
}
