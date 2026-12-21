package com.qzyrium.vpn

import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.vpn.resolveTilePresentation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class QzyriumTileStateTest {
    private val connectedLabel = "Connected"
    private val connectingLabel = "Connecting…"
    private val disconnectedLabel = "Disconnected"
    private val errorLabel = "Connection Error"

    @Test
    fun connectedWithProfileNameShowsProfileNameAndActive() {
        val snap = VpnServiceSnapshot(
            state = VpnConnectionState.CONNECTED,
            activeProfileName = "My Profile",
        )
        val result = resolveTilePresentation(
            snap = snap,
            connectedLabel = connectedLabel,
            connectingLabel = connectingLabel,
            disconnectedLabel = disconnectedLabel,
            errorLabel = errorLabel,
        )
        assertTrue(result.isActive)
        assertEquals("My Profile", result.subtitle)
    }

    @Test
    fun connectedWithBlankProfileNameFallsBackToConnectedLabel() {
        val snap = VpnServiceSnapshot(
            state = VpnConnectionState.CONNECTED,
            activeProfileName = "   ",
        )
        val result = resolveTilePresentation(
            snap = snap,
            connectedLabel = connectedLabel,
            connectingLabel = connectingLabel,
            disconnectedLabel = disconnectedLabel,
            errorLabel = errorLabel,
        )
        assertTrue(result.isActive)
        assertEquals(connectedLabel, result.subtitle)
    }

    @Test
    fun connectingShowsActiveAndConnectingLabel() {
        val snap = VpnServiceSnapshot(
            state = VpnConnectionState.CONNECTING,
            activeProfileName = "My Profile",
        )
        val result = resolveTilePresentation(
            snap = snap,
            connectedLabel = connectedLabel,
            connectingLabel = connectingLabel,
            disconnectedLabel = disconnectedLabel,
            errorLabel = errorLabel,
        )
        assertTrue(result.isActive)
        assertEquals(connectingLabel, result.subtitle)
    }

    @Test
    fun disconnectedShowsInactiveAndDisconnectedLabel() {
        val snap = VpnServiceSnapshot(
            state = VpnConnectionState.DISCONNECTED,
            activeProfileName = "My Profile",
        )
        val result = resolveTilePresentation(
            snap = snap,
            connectedLabel = connectedLabel,
            connectingLabel = connectingLabel,
            disconnectedLabel = disconnectedLabel,
            errorLabel = errorLabel,
        )
        assertFalse(result.isActive)
        assertEquals(disconnectedLabel, result.subtitle)
    }

    @Test
    fun errorShowsInactiveAndErrorLabel() {
        val snap = VpnServiceSnapshot(
            state = VpnConnectionState.ERROR,
            activeProfileName = "My Profile",
            errorMessage = "boom",
        )
        val result = resolveTilePresentation(
            snap = snap,
            connectedLabel = connectedLabel,
            connectingLabel = connectingLabel,
            disconnectedLabel = disconnectedLabel,
            errorLabel = errorLabel,
        )
        assertFalse(result.isActive)
        assertEquals(errorLabel, result.subtitle)
    }
}
