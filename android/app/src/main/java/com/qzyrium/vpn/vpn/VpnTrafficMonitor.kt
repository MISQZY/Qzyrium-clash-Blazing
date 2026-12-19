package com.qzyrium.vpn.vpn

import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.data.TrafficSample
import com.qzyrium.vpn.data.VpnTrafficSnapshot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.WebSocket

/**
 * Manages Mihomo's live `/traffic` WebSocket stream, session totals resync, and idle socket eviction
 * so zero background wakeups occur when the UI is detached or the screen is off.
 */
internal class VpnTrafficMonitor(
    private val scope: CoroutineScope,
    private val apiClient: MihomoApiClient,
    private val isUiActive: () -> Boolean,
    private val isConnected: () -> Boolean,
    private val isCoreConnected: () -> Boolean,
    private val currentTraffic: () -> VpnTrafficSnapshot,
    private val publishTraffic: (VpnTrafficSnapshot) -> Unit,
) {
    private val trafficSocketLock = Any()

    @Volatile
    private var trafficSocket: WebSocket? = null

    @Volatile
    private var trafficSyncJob: Job? = null

    @Volatile
    private var trafficReconnectJob: Job? = null

    val hasOpenSocket: Boolean
        get() = trafficSocket != null

    fun suspendAndEvictSockets(reason: String) {
        close(reason)
        scope.launch {
            apiClient.evictIdleConnections()
            NetworkClients.evictSharedPool()
        }
    }

    fun close(reason: String) {
        val prev: WebSocket?
        synchronized(trafficSocketLock) {
            trafficSyncJob?.cancel()
            trafficSyncJob = null
            trafficReconnectJob?.cancel()
            trafficReconnectJob = null
            prev = trafficSocket
            trafficSocket = null
        }
        prev?.close(1000, reason)
    }

    fun syncTotalsAndOpen() {
        synchronized(trafficSocketLock) {
            trafficSyncJob?.cancel()
            trafficSyncJob = scope.launch {
                val totals = apiClient.getTrafficTotals()
                if (totals != null && isConnected()) {
                    val (dlTotal, ulTotal) = totals
                    val cur = currentTraffic()
                    publishTraffic(
                        cur.copy(
                            sessionDownload = maxOf(cur.sessionDownload, dlTotal),
                            sessionUpload = maxOf(cur.sessionUpload, ulTotal),
                        ),
                    )
                }
                if (isActive && isUiActive() && isCoreConnected()) {
                    open()
                }
            }
        }
    }

    fun open() {
        val prev: WebSocket?
        synchronized(trafficSocketLock) {
            if (!isUiActive()) return
            trafficReconnectJob?.cancel()
            trafficReconnectJob = null
            prev = trafficSocket
            trafficSocket = null
            trafficSocket = apiClient.openTrafficStream(
                onSample = { ws: WebSocket, sample: TrafficSample ->
                    if (ws !== trafficSocket) return@openTrafficStream
                    if (!isConnected()) return@openTrafficStream
                    if (!isUiActive()) {
                        close("UI backgrounded")
                        return@openTrafficStream
                    }
                    val cur = currentTraffic()
                    publishTraffic(
                        VpnTrafficSnapshot(
                            up = sample.up,
                            down = sample.down,
                            sessionDownload = cur.sessionDownload + sample.down,
                            sessionUpload = cur.sessionUpload + sample.up,
                        ),
                    )
                },
                onClosed = { ws ->
                    // Ignore callbacks from superseded/closed sockets so reopening never causes a reconnect storm.
                    synchronized(trafficSocketLock) {
                        if (ws !== trafficSocket) return@openTrafficStream
                        trafficSocket = null
                        if (isUiActive() && isCoreConnected()) {
                            trafficReconnectJob?.cancel()
                            trafficReconnectJob = scope.launch {
                                delay(2000L)
                                if (isActive && isUiActive() && isCoreConnected()) {
                                    open()
                                }
                            }
                        }
                    }
                },
            )
        }
        prev?.close(1000, "Reopening")
    }
}
