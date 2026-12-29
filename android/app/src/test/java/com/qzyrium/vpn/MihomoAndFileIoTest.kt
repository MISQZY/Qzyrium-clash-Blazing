package com.qzyrium.vpn

import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.primaryProxyGroup
import com.qzyrium.vpn.data.primaryProxyTarget
import com.qzyrium.vpn.data.sanitizeLogLevel
import com.qzyrium.vpn.data.visibleGroups
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File

class MihomoAndFileIoTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun buildCoreSettingsJsonProducesSafeAndroidMobileConfig() {
        val settings = AppSettings(
            language = "en",
            mode = RoutingMode.GLOBAL,
            mixedPort = 7899,
            controllerPort = 9099,
            allowLan = true,
            ipv6 = true,
            logLevel = "INVALID_LEVEL",
            userAgent = "QzyriumTest/1.0",
            dnsOverrideEnabled = true,
            dnsFakeIp = true,
            snifferOverrideEnabled = true,
            snifferEnabled = true,
        )

        val raw = MihomoProcessManager.buildCoreSettingsJson(settings)
        val root = JsonFormats.Default.decodeFromString<JsonObject>(raw)
        val general = root["general"]!!.jsonObject
        val kernel = root["kernel"]!!.jsonObject

        assertEquals("en", general["language"]!!.jsonPrimitive.content)
        assertEquals("QzyriumTest/1.0", general["userAgent"]!!.jsonPrimitive.content)

        assertEquals("global", kernel["mode"]!!.jsonPrimitive.content)
        assertEquals(7899, kernel["mixedPort"]!!.jsonPrimitive.int)
        assertEquals(9099, kernel["controllerPort"]!!.jsonPrimitive.int)
        assertTrue(kernel["allowLan"]!!.jsonPrimitive.boolean)
        assertTrue(kernel["ipv6"]!!.jsonPrimitive.boolean)
        assertEquals("warning", kernel["logLevel"]!!.jsonPrimitive.content)
        assertTrue(kernel["mobilePowerSave"]!!.jsonPrimitive.boolean)
        assertEquals(600, kernel["mobileAutoTestIntervalSec"]!!.jsonPrimitive.int)
        assertEquals(0, kernel["mobileAutoTestMaxNodes"]!!.jsonPrimitive.int)

        val secret = kernel["controllerSecret"]!!.jsonPrimitive.content
        assertTrue("controllerSecret must be non-empty", secret.isNotBlank())
        assertEquals(NetworkClients.sessionControllerSecret, secret)

        val tun = kernel["tun"]!!.jsonObject
        assertFalse(tun["enable"]!!.jsonPrimitive.boolean)
        assertFalse(tun["autoRoute"]!!.jsonPrimitive.boolean)
        assertFalse(tun["strictRoute"]!!.jsonPrimitive.boolean)
        assertTrue(tun["ipv6"]!!.jsonPrimitive.boolean)

        val dns = kernel["dns"]?.jsonObject
        assertNotNull(dns)
        assertTrue(dns!!["enable"]!!.jsonPrimitive.boolean)
        assertEquals("fake-ip", dns["enhanced-mode"]!!.jsonPrimitive.content)
        assertEquals("127.0.0.1:1053", dns["listen"]!!.jsonPrimitive.content)

        val sniffer = kernel["sniffer"]?.jsonObject
        assertNotNull(sniffer)
        assertTrue(sniffer!!["enable"]!!.jsonPrimitive.boolean)

        // Verify redir-host and omitted optional blocks
        val minimal = MihomoProcessManager.buildCoreSettingsJson(
            AppSettings(
                logLevel = "DEBUG",
                dnsOverrideEnabled = true,
                dnsFakeIp = false,
                snifferOverrideEnabled = false,
                autoTestIntervalSec = 1800,
                autoTestMaxNodes = 16,
            ),
        )
        val minKernel = JsonFormats.Default.decodeFromString<JsonObject>(minimal)["kernel"]!!.jsonObject
        assertEquals("debug", minKernel["logLevel"]!!.jsonPrimitive.content)
        assertEquals(1800, minKernel["mobileAutoTestIntervalSec"]!!.jsonPrimitive.int)
        assertEquals(16, minKernel["mobileAutoTestMaxNodes"]!!.jsonPrimitive.int)
        assertEquals("redir-host", minKernel["dns"]!!.jsonObject["enhanced-mode"]!!.jsonPrimitive.content)
        assertNull(minKernel["sniffer"])
        assertFalse(minKernel["allowLan"]!!.jsonPrimitive.boolean)
        assertFalse(minKernel["ipv6"]!!.jsonPrimitive.boolean)

        // Verify sanitizeLogLevel directly (existing saved values like "info" remain valid; invalid/null defaults to "warning")
        assertEquals("silent", sanitizeLogLevel(" SILENT "))
        assertEquals("info", sanitizeLogLevel("info"))
        assertEquals("warning", sanitizeLogLevel("Warning"))
        assertEquals("warning", sanitizeLogLevel("unknown"))
        assertEquals("warning", sanitizeLogLevel(null))
        assertEquals("warning", AppSettings().logLevel)
    }

    @Test
    fun highSeverityLogFilterSkipsVerboseLinesAndAcceptsWarningsErrorsFatals() {
        assertFalse(MihomoProcessManager.isHighSeverityRawLogLine("""time="2026-01-01T12:00:00Z" level=info msg="TCP connected""""))
        assertFalse(MihomoProcessManager.isHighSeverityRawLogLine("""time="2026-01-01T12:00:00Z" level=debug msg="dns query""""))
        assertFalse(MihomoProcessManager.isHighSeverityRawLogLine("""level=trace msg="frame""""))
        assertFalse(MihomoProcessManager.isHighSeverityRawLogLine("ordinary stdout line without level"))

        assertTrue(MihomoProcessManager.isHighSeverityRawLogLine("""time="2026-01-01T12:00:00Z" level=warning msg="dial timeout""""))
        assertTrue(MihomoProcessManager.isHighSeverityRawLogLine("""level=warn msg="retrying""""))
        assertTrue(MihomoProcessManager.isHighSeverityRawLogLine("""time="2026-01-01T12:00:00Z" level=error msg="bind failed""""))
        assertTrue(MihomoProcessManager.isHighSeverityRawLogLine("""level=fatal msg="crash""""))
        assertTrue(MihomoProcessManager.isHighSeverityRawLogLine("panic: runtime error"))

        assertFalse(MihomoProcessManager.isHighSeverityLogLevel("info"))
        assertFalse(MihomoProcessManager.isHighSeverityLogLevel("debug"))
        assertTrue(MihomoProcessManager.isHighSeverityLogLevel("warning"))
        assertTrue(MihomoProcessManager.isHighSeverityLogLevel("error"))
        assertTrue(MihomoProcessManager.isHighSeverityLogLevel("fatal"))
    }

    @Test
    fun parseConnectionChainsJsonExtractsOnlyNonEmptyChainsAndIgnoresMetadata() {
        val payload = """
            {
              "downloadTotal": 123456,
              "uploadTotal": 65432,
              "connections": [
                {
                  "id": "conn-1",
                  "metadata": {"host": "example.com", "destinationIP": "93.184.216.34", "network": "tcp"},
                  "upload": 100,
                  "download": 200,
                  "start": "2026-01-01T00:00:00Z",
                  "chains": ["DE-Frankfurt", "PROXY"],
                  "rule": "MATCH",
                  "rulePayload": ""
                },
                {
                  "id": "conn-2",
                  "chains": []
                },
                {
                  "id": "conn-3",
                  "chains": ["DIRECT"]
                }
              ]
            }
        """.trimIndent()
        val chains = MihomoApiClient.parseConnectionChainsJson(payload)
        assertEquals(
            listOf(listOf("DE-Frankfurt", "PROXY"), listOf("DIRECT")),
            chains,
        )

        val nullConnections = """{"downloadTotal":0,"uploadTotal":0,"connections":null}"""
        assertEquals(emptyList<List<String>>(), MihomoApiClient.parseConnectionChainsJson(nullConnections))
    }

    @Test
    fun writeAtomicReplacesContentAndCleansTmpOnWriterFailure() {
        val dir = tempFolder.newFolder("atomic")
        val target = File(dir, "config.yaml")

        // Initial atomic write
        FileIoUtils.writeTextAtomic(target, "version: 1\n", allowCopyFallback = true)
        assertEquals("version: 1\n", target.readText(Charsets.UTF_8))
        assertEquals(0, dir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty().size)

        // Successful replacement
        FileIoUtils.writeTextAtomic(target, "version: 2\n", allowCopyFallback = true)
        assertEquals("version: 2\n", target.readText(Charsets.UTF_8))
        assertEquals(0, dir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty().size)

        // Failing writer must preserve previous file and leave zero .tmp files
        try {
            FileIoUtils.writeAtomic(target, allowCopyFallback = true) { out ->
                out.write("partial-corrupt-data".toByteArray(Charsets.UTF_8))
                throw IllegalStateException("simulated disk failure")
            }
            fail("Expected simulated failure to be rethrown")
        } catch (e: IllegalStateException) {
            assertEquals("simulated disk failure", e.message)
        }
        assertEquals("version: 2\n", target.readText(Charsets.UTF_8))
        assertEquals(0, dir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty().size)
    }

    @Test
    fun copyBoundedAndReadBytesBoundedEnforceExactLimits() {
        val exactPayload = ByteArray(1024) { (it and 0xFF).toByte() }

        // Exact boundary succeeds
        val out = ByteArrayOutputStream()
        val copied = FileIoUtils.copyBounded(
            input = ByteArrayInputStream(exactPayload),
            output = out,
            maxBytes = 1024L,
        )
        assertEquals(1024L, copied)
        assertArrayEquals(exactPayload, out.toByteArray())

        val readExact = FileIoUtils.readBytesBounded(
            input = ByteArrayInputStream(exactPayload),
            maxBytes = 1024L,
        )
        assertArrayEquals(exactPayload, readExact)

        // Overflow by 1 byte throws with custom limit error message
        val oversized = ByteArray(1025) { 0x2A }
        try {
            FileIoUtils.readBytesBounded(
                input = ByteArrayInputStream(oversized),
                maxBytes = 1024L,
                limitErrorMessage = { "Custom size exceeded" },
            )
            fail("Expected IllegalArgumentException on overflow")
        } catch (e: IllegalArgumentException) {
            assertEquals("Custom size exceeded", e.message)
        }

        // Empty input returns 0 bytes
        assertEquals(0, FileIoUtils.readBytesBounded(ByteArrayInputStream(ByteArray(0)), 1024L).size)
    }

    @Test
    fun proxyGroupPreservesSubscriptionOrderAndResolvesPrimarySelectorAndManualOverride() {
        val auto = ProxyGroup(name = "Auto", type = "URLTest", now = "DE-1", all = listOf("DE-1", "NL-1"))
        val fallback = ProxyGroup(name = "Reserve", type = "Fallback", now = "Auto", fixed = "NL-1", all = listOf("Auto", "DE-1", "NL-1"))
        val main = ProxyGroup(name = "Основная прокси-группа", type = "Selector", now = "Auto", all = listOf("Auto", "DE-1"))
        val global = ProxyGroup(name = "GLOBAL", type = "Selector", now = "Основная прокси-группа", all = listOf("Auto", "Reserve", "Основная прокси-группа"))
        val lb = ProxyGroup(name = "LB", type = "LoadBalance", now = "DE-1", all = listOf("DE-1", "NL-1"))

        val raw = listOf(auto, fallback, main, lb, global)

        assertEquals("Основная прокси-группа", raw.primaryProxyGroup(RoutingMode.RULE)?.name)
        assertEquals("Основная прокси-группа", raw.primaryProxyTarget(RoutingMode.RULE))
        assertEquals("GLOBAL", raw.primaryProxyGroup(RoutingMode.GLOBAL)?.name)
        assertEquals("GLOBAL", raw.primaryProxyTarget(RoutingMode.GLOBAL))
        assertEquals(
            listOf("GLOBAL", "Auto", "Reserve", "Основная прокси-группа", "LB"),
            raw.visibleGroups(RoutingMode.GLOBAL).map { it.name },
        )
        assertEquals(
            listOf("Auto", "Reserve", "Основная прокси-группа", "LB"),
            raw.visibleGroups(RoutingMode.RULE).map { it.name },
        )

        assertTrue(main.isManuallySelectable)
        assertFalse(main.isManualOverrideType)
        assertTrue(fallback.isManuallySelectable)
        assertTrue(fallback.isManualOverrideType)
        assertTrue(auto.isManuallySelectable)
        assertTrue(auto.isManualOverrideType)
        assertFalse(lb.isManuallySelectable)
        assertFalse(lb.isManualOverrideType)
    }
}
