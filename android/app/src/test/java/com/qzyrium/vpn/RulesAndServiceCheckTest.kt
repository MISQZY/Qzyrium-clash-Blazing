package com.qzyrium.vpn

import com.qzyrium.vpn.core.ServiceCheckPreset
import com.qzyrium.vpn.core.ServiceCheckRunner
import com.qzyrium.vpn.core.ServiceCheckTarget
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.countryCodeToFlag
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatDuration
import com.qzyrium.vpn.data.formatIsoTimestamp
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.tv.SimpleQrEncoder
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.ui.screens.classifyHostToRule
import com.qzyrium.vpn.ui.screens.serviceCheckDetailResId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.net.ConnectException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import javax.net.ssl.SSLException

class RulesAndServiceCheckTest {

    @Test
    fun classifyHostToRuleHandlesUrlsIpsCidrsIpv6PortsAndWww() {
        assertEquals(
            "DOMAIN-SUFFIX" to "example.com",
            classifyHostToRule("https://www.example.com/watch?v=1#top"),
        )
        assertEquals(
            "DOMAIN-SUFFIX" to "www.example.com",
            classifyHostToRule("https://www.example.com/path", stripWww = false),
        )
        assertEquals(
            "DOMAIN-SUFFIX" to "api.example.com",
            classifyHostToRule("api.example.com:8443"),
        )
        assertEquals(
            "IP-CIDR" to "8.8.8.8/32",
            classifyHostToRule("8.8.8.8"),
        )
        assertEquals(
            "IP-CIDR" to "192.168.1.0/24",
            classifyHostToRule("192.168.1.0/24"),
        )
        assertEquals(
            "IP-CIDR" to "1.1.1.1/32",
            classifyHostToRule("1.1.1.1:443"),
        )
        assertEquals(
            "IP-CIDR6" to "2001:db8::1/128",
            classifyHostToRule("2001:db8::1"),
        )
        assertEquals(
            "IP-CIDR6" to "2001:db8::/32",
            classifyHostToRule("2001:db8::/32"),
        )
        assertEquals(
            "IP-CIDR6" to "2001:db8::1/128",
            classifyHostToRule("[2001:db8::1]:443"),
        )
        assertEquals(
            "IP-CIDR" to "9.9.9.9/32",
            classifyHostToRule("   ", fallbackIp = "9.9.9.9"),
        )
    }

    @Test
    fun serviceCheckRunnerMatchesExpectedStatusesAndDetectsRegions() {
        assertTrue(ServiceCheckRunner.matchesExpectedStatus("204", 204))
        assertFalse(ServiceCheckRunner.matchesExpectedStatus("204", 200))
        assertTrue(ServiceCheckRunner.matchesExpectedStatus("200-399", 200))
        assertTrue(ServiceCheckRunner.matchesExpectedStatus("200-399", 302))
        assertFalse(ServiceCheckRunner.matchesExpectedStatus("200-399", 403))
        assertTrue(ServiceCheckRunner.matchesExpectedStatus("200/204,301-302", 204))
        assertTrue(ServiceCheckRunner.matchesExpectedStatus("200/204,301-302", 301))
        assertFalse(ServiceCheckRunner.matchesExpectedStatus("200/204,301-302", 500))

        val chatGptTarget = ServiceCheckTarget(
            id = "chatgpt",
            name = "ChatGPT",
            url = "https://chatgpt.com/cdn-cgi/trace",
            preset = ServiceCheckPreset.CHATGPT,
        )
        assertEquals(
            "US",
            ServiceCheckRunner.detectRegionFromResponse(
                chatGptTarget,
                "fl=123\nh=chatgpt.com\nloc=us\ntls=TLSv1.3\n",
                chatGptTarget.url,
            ),
        )

        val jsonTarget = ServiceCheckTarget(id = "generic", name = "API", url = "https://example.com")
        assertEquals(
            "DE",
            ServiceCheckRunner.detectRegionFromResponse(
                jsonTarget,
                """{"ok":true,"countryCode":"de"}""",
                jsonTarget.url,
            ),
        )
        assertEquals(
            "JP",
            ServiceCheckRunner.detectRegionFromResponse(
                jsonTarget,
                """{"country_code":"jp"}""",
                jsonTarget.url,
            ),
        )

        val netflixTarget = ServiceCheckTarget(
            id = "netflix",
            name = "Netflix",
            url = "https://www.netflix.com/title/70143836",
            preset = ServiceCheckPreset.NETFLIX,
        )
        assertEquals(
            "GB",
            ServiceCheckRunner.detectRegionFromResponse(
                netflixTarget,
                "<html>Netflix</html>",
                "https://www.netflix.com/gb-en/title/70143836",
            ),
        )

        assertEquals("Timeout", ServiceCheckRunner.classifyNetworkError(SocketTimeoutException("timed out")))
        assertEquals("DNS Error", ServiceCheckRunner.classifyNetworkError(UnknownHostException("nxdomain")))
        assertEquals("TLS Error", ServiceCheckRunner.classifyNetworkError(SSLException("handshake")))
        assertEquals("Connection Refused", ServiceCheckRunner.classifyNetworkError(ConnectException("refused")))
        assertEquals("Connection Reset", ServiceCheckRunner.classifyNetworkError(SocketException("reset")))
        assertEquals("Network Error", ServiceCheckRunner.classifyNetworkError(IOException("io")))
    }

    @Test
    fun tvWebImportServerValidatesTokensEscapesHtmlLocalizesPagesAndEncodesQr() {
        val enServer = TvWebImportServer(
            onImportUrl = { _, _ -> },
            onImportYaml = { _, _ -> },
            isRu = { false },
        )
        val ruServer = TvWebImportServer(
            onImportUrl = { _, _ -> },
            onImportYaml = { _, _ -> },
            isRu = { true },
        )

        // Constant-time token check
        assertTrue(enServer.constantTimeEquals("abc123def456", "abc123def456"))
        assertFalse(enServer.constantTimeEquals("abc123def457", "abc123def456"))
        assertFalse(enServer.constantTimeEquals("short", "abc123def456"))
        assertFalse(enServer.constantTimeEquals("", "abc123def456"))
        assertFalse(enServer.constantTimeEquals(null, "abc123def456"))
        assertFalse(enServer.constantTimeEquals("abc", ""))

        // XSS HTML escaping
        val xss = """<script>alert("xss" & '1')</script>"""
        assertEquals(
            "&lt;script&gt;alert(&quot;xss&quot; &amp; &#39;1&#39;)&lt;/script&gt;",
            enServer.escapeHtml(xss),
        )

        // Localized HTML rendering & escaping of error/token attributes
        val enForm = enServer.renderFormHtml("tok\"1", "<img src=x>")
        assertTrue(enForm.contains("""<html lang="en">"""))
        assertTrue(enForm.contains("Send to TV"))
        assertTrue(enForm.contains("tok&quot;1"))
        assertTrue(enForm.contains("&lt;img src=x&gt;"))
        assertFalse(enForm.contains("<img src=x>"))

        val ruForm = ruServer.renderFormHtml("tok1", null)
        assertTrue(ruForm.contains("""<html lang="ru">"""))
        assertTrue(ruForm.contains("Отправить на ТВ"))

        val ruSuccess = ruServer.renderSuccessHtml()
        assertTrue(ruSuccess.contains("""<html lang="ru">"""))
        assertTrue(ruSuccess.contains("Отправлено на Android TV"))

        val enSuccess = enServer.renderSuccessHtml()
        assertTrue(enSuccess.contains("""<html lang="en">"""))
        assertTrue(enSuccess.contains("Sent to Android TV"))

        // QR encoder
        assertNull(SimpleQrEncoder.encode(""))
        assertNull(SimpleQrEncoder.encode("   "))
        val matrix = SimpleQrEncoder.encode("http://192.168.1.50:48123/?token=abcdef0123456789abcdef01")
        assertNotNull(matrix)
        assertTrue(matrix!!.size >= 21)
        assertEquals(matrix.size, matrix[0].size)
        val darkModules = matrix.sumOf { row -> row.count { it } }
        val lightModules = matrix.sumOf { row -> row.count { !it } }
        assertTrue("QR matrix must contain dark modules", darkModules > 0)
        assertTrue("QR matrix must contain light modules", lightModules > 0)
    }

    @Test
    fun modelsFormatBytesDurationFlagsAndDisplayRules() {
        assertEquals("0 B", formatBytes(0L))
        assertEquals("0 B", formatBytes(-100L))
        assertEquals("512 B", formatBytes(512L))
        assertEquals("1.00 KB", formatBytes(1024L))
        assertEquals("1.50 MB", formatBytes(1024L * 1024L + 512L * 1024L))
        assertEquals("2.00 GB", formatBytes(2L * 1024L * 1024L * 1024L))
        assertEquals("0 Б", formatBytes(0L, isRu = true))
        assertEquals("1.50 МБ", formatBytes(1024L * 1024L + 512L * 1024L, isRu = true))

        assertEquals("0 B/s", formatSpeed(0L))
        assertEquals("1.50 MB/s", formatSpeed(1024L * 1024L + 512L * 1024L))
        assertEquals("0 Б/с", formatSpeed(0L, isRu = true))
        assertEquals("1.50 МБ/с", formatSpeed(1024L * 1024L + 512L * 1024L, isRu = true))

        assertEquals(R.string.service_detail_originals_only, serviceCheckDetailResId("Originals only"))
        assertEquals(R.string.service_detail_timeout, serviceCheckDetailResId("Timeout"))
        assertEquals(R.string.service_detail_dns_error, serviceCheckDetailResId("DNS Error"))
        assertEquals(R.string.service_detail_tls_error, serviceCheckDetailResId("TLS Error"))
        assertEquals(R.string.service_detail_connection_refused, serviceCheckDetailResId("Connection Refused"))
        assertEquals(R.string.service_detail_connection_reset, serviceCheckDetailResId("Connection Reset"))
        assertEquals(R.string.service_detail_protocol_error, serviceCheckDetailResId("Protocol Error"))
        assertEquals(R.string.service_detail_interrupted, serviceCheckDetailResId("Interrupted"))
        assertEquals(R.string.service_detail_network_error, serviceCheckDetailResId("Network Error"))
        assertEquals(R.string.service_detail_error, serviceCheckDetailResId("Error"))
        assertEquals(R.string.service_detail_unreachable, serviceCheckDetailResId("unreachable"))
        assertEquals(R.string.service_detail_blocked, serviceCheckDetailResId("blocked"))
        assertEquals(R.string.service_detail_restricted, serviceCheckDetailResId("restricted"))
        assertEquals(R.string.service_detail_available, serviceCheckDetailResId("available"))
        assertEquals(R.string.service_detail_unknown, serviceCheckDetailResId("unknown"))
        assertEquals(R.string.service_detail_challenged, serviceCheckDetailResId("challenged"))
        assertEquals(R.string.service_detail_rejected, serviceCheckDetailResId("rejected"))
        assertEquals(null, serviceCheckDetailResId("HTTP 403"))

        assertEquals("", formatIsoTimestamp(""))
        assertEquals("", formatIsoTimestamp("0001-01-01T00:00:00Z"))
        assertEquals("2026-04-12 10:20:30", formatIsoTimestamp("2026-04-12T10:20:30.123456Z"))

        assertEquals("00:00:00", formatDuration(0L))
        assertEquals("00:00:00", formatDuration(-5000L))
        assertEquals("00:01:05", formatDuration(65_000L))
        assertEquals("01:02:03", formatDuration((3600L + 120L + 3L) * 1000L))

        assertEquals("\uD83C\uDDFA\uD83C\uDDF8", countryCodeToFlag("US"))
        assertEquals("\uD83C\uDDE9\uD83C\uDDEA", countryCodeToFlag(" de "))
        assertEquals("", countryCodeToFlag("USA"))
        assertEquals("", countryCodeToFlag("1A"))
        assertEquals("", countryCodeToFlag(null))

        val domainRule = CustomRuleItem(
            id = "1",
            type = "DOMAIN-SUFFIX",
            payload = "example.com",
            proxy = "PROXY",
        )
        assertEquals("DOMAIN-SUFFIX,example.com,PROXY", domainRule.displayRule)

        val cidrRule = CustomRuleItem(
            id = "2",
            type = "IP-CIDR",
            payload = "10.0.0.0/8",
            proxy = "DIRECT",
            additionalParams = listOf("no-resolve", "  "),
        )
        assertEquals("IP-CIDR,10.0.0.0/8,DIRECT,no-resolve", cidrRule.displayRule)

        val matchRule = CustomRuleItem(
            id = "3",
            type = "MATCH",
            payload = "ignored",
            proxy = "PROXY",
        )
        assertEquals("MATCH,PROXY", matchRule.displayRule)
    }

    @Test(expected = com.qzyrium.vpn.core.SsrfBlockedException::class)
    fun serviceCheckValidateRedirectTargetRethrowsSsrfBlockedException() {
        val url = okhttp3.HttpUrl.Builder()
            .scheme("https")
            .host("internal.example.com")
            .build()
        ServiceCheckRunner.validateRedirectTarget(url) {
            throw com.qzyrium.vpn.core.SsrfBlockedException("Blocked internal IP")
        }
    }

    @Test
    fun serviceCheckValidateRedirectTargetAllowsPlainUnknownHostException() {
        val url = okhttp3.HttpUrl.Builder()
            .scheme("https")
            .host("remote-only.example.com")
            .build()
        ServiceCheckRunner.validateRedirectTarget(url) {
            throw UnknownHostException("Not resolvable locally")
        }
    }
}
