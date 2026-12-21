package com.qzyrium.vpn

import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.ProfileAutoTestInspector
import com.qzyrium.vpn.data.VpnDiagnosticsSnapshot
import com.qzyrium.vpn.data.VpnTrafficSnapshot
import com.qzyrium.vpn.vpn.VpnTrafficMonitor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import okhttp3.Request
import okhttp3.WebSocket
import okio.ByteString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.util.concurrent.atomic.AtomicLong

class VpnDiagnosticsTest {

    private class FakeWebSocket : WebSocket {
        override fun request(): Request = Request.Builder().url("http://127.0.0.1/traffic").build()
        override fun queueSize(): Long = 0L
        override fun send(text: String): Boolean = true
        override fun send(bytes: ByteString): Boolean = true
        override fun close(code: Int, reason: String?): Boolean = true
        override fun cancel() = Unit
    }

    @Test
    fun inspectRenderedYamlManualOnlyReportsZeroAutoGroups() {
        val yaml = """
            proxies:
              - name: SecretServer
                server: 1.2.3.4
            proxy-groups:
              - name: PROXY
                type: select
                proxies:
                  - SecretServer
            rules:
              - MATCH,PROXY
        """.trimIndent()

        val summary = ProfileAutoTestInspector.inspectRenderedYaml(yaml)
        assertEquals(0, summary.autoGroupCount)
        assertEquals(0, summary.candidateCount)
        assertNull(summary.minIntervalSec)
    }

    @Test
    fun inspectRenderedYamlCountsBlockAndFlowAutoGroups() {
        val yaml = """
            proxy-groups:
              - name: PROXY
                type: select
                proxies: [AUTO, N1]
              - name: AUTO
                type: url-test
                interval: 600
                proxies:
                  - N1
                  - N2
                  - N3
                  - N4
                  - N5
              - name: FB
                type: fallback
                interval: 1800
                proxies: [N1, N2, N3]
              - name: LB
                type: load-balance
                interval: 1200
                proxies: ["Node, One", "Node Two"]
            rules:
              - MATCH,PROXY
        """.trimIndent()

        val summary = ProfileAutoTestInspector.inspectRenderedYaml(yaml)
        assertEquals(3, summary.autoGroupCount)
        assertEquals(10, summary.candidateCount)
        assertEquals(600, summary.minIntervalSec)
    }

    @Test
    fun trafficMonitorAccumulatesActiveDurationAcrossOpenAndClose() {
        val nowMs = AtomicLong(1_000L)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val monitor = VpnTrafficMonitor(
                scope = scope,
                apiClient = MihomoApiClient(),
                isUiActive = { true },
                isConnected = { true },
                isCoreConnected = { true },
                currentTraffic = { VpnTrafficSnapshot() },
                publishTraffic = {},
                clockMs = { nowMs.get() },
                openStream = { _, _ -> FakeWebSocket() },
            )

            assertEquals(0L, monitor.totalActiveDurationMs())

            monitor.open()
            nowMs.addAndGet(2_500L)
            assertEquals(2_500L, monitor.totalActiveDurationMs())

            monitor.close("Screen off")
            nowMs.addAndGet(10_000L)
            // Must not accumulate while closed.
            assertEquals(2_500L, monitor.totalActiveDurationMs())

            monitor.open()
            nowMs.addAndGet(1_200L)
            assertEquals(3_700L, monitor.totalActiveDurationMs())

            monitor.close("Detached")
            assertEquals(3_700L, monitor.totalActiveDurationMs())
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun diagnosticsSnapshotDefaultsAreZero() {
        val snap = VpnDiagnosticsSnapshot()
        assertEquals(0L, snap.coreStarts)
        assertEquals(0L, snap.readinessProbes)
        assertEquals(0L, snap.reloads)
        assertEquals(0L, snap.trafficMonitorActiveMs)
    }
}
