package com.qzyrium.vpn

import com.qzyrium.vpn.vpn.QzyriumVpnService
import com.qzyrium.vpn.vpn.UnderlyingNetworkTracker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BackgroundWakeupHygieneTest {
    @Test
    fun networkTrackerSuppressesRssiJitterWithUnchangedPriority() {
        val tracker = UnderlyingNetworkTracker<String>()

        val first = tracker.onAvailable("wifi", priority = 120)
        assertTrue(first.selectionChanged)
        assertEquals("wifi", first.best)
        assertFalse(first.switchedOrRecovered)

        // Simulate 1,000 RSSI / link-speed callbacks with unchanged (isValid=true, priority=120).
        repeat(1000) {
            val jitter = tracker.onCapabilitiesChanged("wifi", isValid = true, priority = 120)
            assertFalse("jitter callback #$it must not trigger selection change", jitter.selectionChanged)
            assertFalse(jitter.switchedOrRecovered)
            assertEquals("wifi", jitter.best)
        }
    }

    @Test
    fun networkTrackerDetectsHandoffValidationChangesAndOfflineRecovery() {
        val tracker = UnderlyingNetworkTracker<String>()

        // Initial Wi-Fi validated
        assertEquals("wifi", tracker.onAvailable("wifi", priority = 120).best)

        // Cellular comes up unvalidated -> Wi-Fi remains best
        val cellUnval = tracker.onAvailable("cell", priority = 10)
        assertFalse(cellUnval.selectionChanged)
        assertEquals("wifi", cellUnval.best)

        // Wi-Fi loses validation -> switches to validated cellular
        val cellVal = tracker.onCapabilitiesChanged("cell", isValid = true, priority = 110)
        assertFalse(cellVal.selectionChanged)
        val wifiLostVal = tracker.onCapabilitiesChanged("wifi", isValid = true, priority = 20)
        assertTrue(wifiLostVal.selectionChanged)
        assertEquals("cell", wifiLostVal.best)
        assertTrue(wifiLostVal.switchedOrRecovered)

        // All networks lost -> offline
        assertTrue(tracker.onLost("wifi").selectionChanged.not())
        val cellLost = tracker.onLost("cell")
        assertTrue(cellLost.selectionChanged)
        assertNull(cellLost.best)
        assertFalse(cellLost.switchedOrRecovered)

        // Recovering from offline gap triggers switchedOrRecovered so stale sockets close
        val recovered = tracker.onAvailable("wifi2", priority = 120)
        assertTrue(recovered.selectionChanged)
        assertEquals("wifi2", recovered.best)
        assertTrue(recovered.switchedOrRecovered)
    }

    @Test
    fun networkTrackerIgnoresUnknownInvalidUpdates() {
        val tracker = UnderlyingNetworkTracker<String>()
        val decision = tracker.onCapabilitiesChanged("unknown", isValid = false, priority = 0)
        assertFalse(decision.selectionChanged)
        assertFalse(decision.switchedOrRecovered)
        assertNull(decision.best)
    }

    @Test
    fun trimLogsForMemoryPressureRetainsLatestEntries() {
        QzyriumVpnService.clearLogs()
        for (i in 1..200) {
            QzyriumVpnService.appendLog("info", "msg-$i", "mihomo")
        }
        QzyriumVpnService.trimLogsForMemoryPressure(maxEntries = 32)
        val remaining = QzyriumVpnService.currentLogsSnapshot()
        assertEquals(32, remaining.size)
        assertEquals("msg-169", remaining.first().payload)
        assertEquals("msg-200", remaining.last().payload)
        QzyriumVpnService.clearLogs()
    }
}
