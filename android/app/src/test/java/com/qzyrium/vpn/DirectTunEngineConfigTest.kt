package com.qzyrium.vpn

import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.TunEngine
import com.qzyrium.vpn.data.TunStack
import com.qzyrium.vpn.data.VpnDiagnosticsSnapshot
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.vpn.TunAppFilterPlan
import com.qzyrium.vpn.vpn.VpnIpcContract
import com.qzyrium.vpn.vpn.VpnTunBuilder
import java.io.File
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DirectTunEngineConfigTest {
    @Test
    fun buildCoreSettingsJsonSwitchesBetweenHevAndDirectTunFd() {
        val settings = AppSettings()

        val hevJson = JsonFormats.Default.parseToJsonElement(
            MihomoProcessManager.buildCoreSettingsJson(settings, directTunFd = null),
        ).jsonObject
        val hevTun = hevJson["kernel"]!!.jsonObject["tun"]!!.jsonObject
        assertFalse(hevTun["enable"]!!.jsonPrimitive.boolean)
        assertNull(hevTun["fileDescriptor"])

        val directJson = JsonFormats.Default.parseToJsonElement(
            MihomoProcessManager.buildCoreSettingsJson(
                settings,
                directTunFd = MihomoProcessManager.DIRECT_TUN_INHERITED_FD,
            ),
        ).jsonObject
        val directTun = directJson["kernel"]!!.jsonObject["tun"]!!.jsonObject
        assertTrue(directTun["enable"]!!.jsonPrimitive.boolean)
        assertEquals(3, directTun["fileDescriptor"]!!.jsonPrimitive.int)
        assertEquals("gvisor", directTun["stack"]!!.jsonPrimitive.content)
        assertFalse(directTun["autoRoute"]!!.jsonPrimitive.boolean)
        assertFalse(directTun["strictRoute"]!!.jsonPrimitive.boolean)
    }

    @Test
    fun appSettingsDefaultsToDirectAndRoundTripsHevTunEngine() {
        assertEquals(TunEngine.MIHOMO_DIRECT, AppSettings().tunEngine)
        val encoded = JsonFormats.Default.encodeToString(AppSettings(tunEngine = TunEngine.HEV))
        val decoded = JsonFormats.Default.decodeFromString<AppSettings>(encoded)
        assertEquals(TunEngine.HEV, decoded.tunEngine)
    }

    @Test
    fun invalidDirectTunFdBelow3FallsBackToDisabledTun() {
        val obj = JsonFormats.Default.parseToJsonElement(
            MihomoProcessManager.buildCoreSettingsJson(AppSettings(), directTunFd = 2),
        ) as JsonObject
        val tun = obj["kernel"]!!.jsonObject["tun"]!!.jsonObject
        assertFalse(tun["enable"]!!.jsonPrimitive.boolean)
        assertNull(tun["fileDescriptor"])
    }

    @Test
    fun diagnosticsSnapshotIncludesActiveTunEngineField() {
        val snap = VpnServiceSnapshot(
            diagnostics = VpnDiagnosticsSnapshot(
                coreStarts = 1L,
                readinessProbes = 2L,
                reloads = 3L,
                trafficMonitorActiveMs = 4500L,
                activeTunEngine = "direct-tun",
            ),
        )
        assertEquals("direct-tun", snap.diagnostics.activeTunEngine)
        assertEquals("diag_tun_engine", VpnIpcContract.KEY_DIAG_TUN_ENGINE)
    }

    @Test
    fun parseTunEnabledJsonDetectsActiveAndDisabledConfigs() {
        assertTrue(MihomoApiClient.parseTunEnabledJson("""{"tun":{"enable":true,"stack":"gVisor"}}"""))
        assertFalse(MihomoApiClient.parseTunEnabledJson("""{"tun":{"enable":false,"stack":"gVisor"}}"""))
        assertFalse(MihomoApiClient.parseTunEnabledJson("""{}"""))
    }

    @Test
    fun tunStackRoundTripsAndOverridesDirectTunJson() {
        assertEquals(TunStack.GVISOR, AppSettings().tunStack)
        for (stack in TunStack.entries) {
            val encoded = JsonFormats.Default.encodeToString(AppSettings(tunStack = stack))
            val decoded = JsonFormats.Default.decodeFromString<AppSettings>(encoded)
            assertEquals(stack, decoded.tunStack)

            val jsonObj = JsonFormats.Default.parseToJsonElement(
                MihomoProcessManager.buildCoreSettingsJson(
                    settings = AppSettings(tunStack = stack),
                    directTunFd = MihomoProcessManager.DIRECT_TUN_INHERITED_FD,
                ),
            ).jsonObject
            assertEquals(
                stack.wireValue,
                jsonObj["kernel"]!!.jsonObject["tun"]!!.jsonObject["stack"]!!.jsonPrimitive.content,
            )
        }

        val overridden = JsonFormats.Default.parseToJsonElement(
            MihomoProcessManager.buildCoreSettingsJson(
                settings = AppSettings(tunStack = TunStack.MIXED),
                directTunFd = MihomoProcessManager.DIRECT_TUN_INHERITED_FD,
                directTunStackOverride = TunStack.GVISOR,
            ),
        ).jsonObject
        assertEquals(
            "gvisor",
            overridden["kernel"]!!.jsonObject["tun"]!!.jsonObject["stack"]!!.jsonPrimitive.content,
        )
    }

    @Test
    fun fileContainsAsciiMarkerDetectsAcrossChunkBoundaryAndRejectsMissing() {
        val marker = MihomoProcessManager.PROTECT_HOOK_MARKER
        val markerBytes = marker.toByteArray(Charsets.US_ASCII)
        val tmpDir = kotlin.io.path.createTempDirectory("qzyrium-marker-test").toFile()
        try {
            val crossBoundary = File(tmpDir, "cross.bin")
            val chunkSize = 64 * 1024
            val content = ByteArray(chunkSize + 64) { 'A'.code.toByte() }
            val startPos = chunkSize - (markerBytes.size / 2)
            System.arraycopy(markerBytes, 0, content, startPos, markerBytes.size)
            crossBoundary.writeBytes(content)
            assertTrue(MihomoProcessManager.fileContainsAsciiMarker(crossBoundary, marker))

            val missing = File(tmpDir, "missing.bin")
            missing.writeBytes(ByteArray(chunkSize + 128) { 'B'.code.toByte() })
            assertFalse(MihomoProcessManager.fileContainsAsciiMarker(missing, marker))
            assertFalse(MihomoProcessManager.fileContainsAsciiMarker(File(tmpDir, "nonexistent.bin"), marker))
        } finally {
            tmpDir.deleteRecursively()
        }
    }

    @Test
    fun resolveAppFilterPlanHandlesExcludeSelfAcrossSplitTunnelModes() {
        val self = "com.qzyrium.vpn.debug"
        val selected = setOf("com.android.chrome", "org.mozilla.firefox", self)

        assertEquals(
            TunAppFilterPlan(disallowPackages = listOf(self)),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.DISABLED, emptySet(), excludeSelf = true),
        )
        assertEquals(
            TunAppFilterPlan(),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.DISABLED, emptySet(), excludeSelf = false),
        )

        assertEquals(
            TunAppFilterPlan(disallowPackages = listOf(self, "com.android.chrome", "org.mozilla.firefox")),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.BYPASS_SELECTED, selected, excludeSelf = true),
        )
        assertEquals(
            TunAppFilterPlan(disallowPackages = listOf("com.android.chrome", "org.mozilla.firefox")),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.BYPASS_SELECTED, selected, excludeSelf = false),
        )

        assertEquals(
            TunAppFilterPlan(allowPackages = listOf("com.android.chrome", "org.mozilla.firefox")),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.PROXY_ONLY_SELECTED, selected, excludeSelf = true),
        )
        assertEquals(
            TunAppFilterPlan(allowPackages = listOf("com.android.chrome", "org.mozilla.firefox", self)),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.PROXY_ONLY_SELECTED, selected, excludeSelf = false),
        )

        assertEquals(
            TunAppFilterPlan(disallowPackages = listOf(self)),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.PROXY_ONLY_SELECTED, setOf(self), excludeSelf = true),
        )
        assertEquals(
            TunAppFilterPlan(),
            VpnTunBuilder.resolveAppFilterPlan(self, SplitTunnelMode.PROXY_ONLY_SELECTED, setOf(self), excludeSelf = false),
        )
    }
}
