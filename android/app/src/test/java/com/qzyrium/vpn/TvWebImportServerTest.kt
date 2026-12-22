package com.qzyrium.vpn

import com.qzyrium.vpn.tv.TvWebImportServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicLong

class TvWebImportServerTest {

    private fun createServer(
        isRu: Boolean = false,
        nowMs: AtomicLong = AtomicLong(1_000_000L),
    ): TvWebImportServer = TvWebImportServer(
        onImportUrl = { _, _ -> },
        onImportYaml = { _, _ -> },
        isRu = { isRu },
        clockMs = nowMs::get,
    )

    @Test
    fun constantTimeEqualsValidatesTokensStrictly() {
        val server = createServer()
        assertTrue(server.constantTimeEquals("a1b2c3d4e5f6", "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals("a1b2c3d4e5f7", "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals("a1b2c3", "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals("A1B2C3D4E5F6", "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals(null, "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals("", "a1b2c3d4e5f6"))
        assertFalse(server.constantTimeEquals("a1b2c3d4e5f6", ""))
        assertFalse(server.constantTimeEquals("", ""))
    }

    @Test
    fun escapeHtmlAndFormRenderNeutralizeMarkupInjection() {
        val server = createServer(isRu = false)
        assertEquals(
            "&lt;script&gt;alert(&quot;x&quot; &amp; &#39;y&#39;)&lt;/script&gt;",
            server.escapeHtml("""<script>alert("x" & 'y')</script>"""),
        )

        val htmlWithError = server.renderFormHtml(
            token = "tok\"'><",
            error = "<img src=x onerror=alert(1)>",
        )
        assertFalse(htmlWithError.contains("<img src=x"))
        assertTrue(htmlWithError.contains("&lt;img src=x onerror=alert(1)&gt;"))
        assertTrue(htmlWithError.contains("""value="tok&quot;&#39;&gt;&lt;""""))
        assertTrue(htmlWithError.contains("<form method=\"POST\" action=\"/\">"))

        val htmlNoToken = server.renderFormHtml(token = null, error = "Denied")
        assertFalse(htmlNoToken.contains("<form"))
        assertTrue(htmlNoToken.contains("Denied"))

        val ruServer = createServer(isRu = true)
        val ruHtml = ruServer.renderFormHtml(token = "abc", error = null)
        assertTrue(ruHtml.contains("""<html lang="ru">"""))
        assertTrue(ruHtml.contains("Отправить на ТВ"))
    }

    @Test
    fun isValidImportUrlAcceptsHttpsAndShareLinksAndRejectsHttpAndUnsafeInputs() {
        val valid = listOf(
            "https://sub.example.com/clash?token=abc123",
            "  https://1.1.1.1/sub  ",
            "https://[2606:4700:4700::1111]/sub",
            "vless://uuid@example.com:443#Node",
            "ss://YWVz@1.2.3.4:8388#Node2",
            "hy2://secret@example.com:443#Hy2",
            "wireguard://key@example.com:51820#WG",
        )
        for (url in valid) {
            assertTrue("Expected valid URL: $url", TvWebImportServer.isValidImportUrl(url))
        }

        val invalid = listOf(
            "",
            "   ",
            "not-a-url",
            "http://sub.example.com:8080/profile.yaml",
            "ftp://example.com/sub",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "vless://",
            "https://user:pass@example.com/sub",
            "https://localhost/sub",
            "http://127.0.0.1:8080/sub",
            "https://192.168.1.1/sub",
            "http://10.0.0.1/sub",
            "https://169.254.169.254/latest/meta-data/",
            "https://[::1]/sub",
            "https://0x7f000001/sub",
            "http://intranet/sub",
            "https://example.com/sub\r\nInjected: 1",
            "https://example.com/" + "a".repeat(TvWebImportServer.MAX_URL_LENGTH),
        )
        for (url in invalid) {
            assertFalse("Expected invalid URL: $url", TvWebImportServer.isValidImportUrl(url))
        }
    }

    @Test
    fun isValidImportYamlAcceptsYamlAndShareLinksAndRejectsInvalidOrOversized() {
        val valid = listOf(
            "proxies:\n  - name: DE\n    type: ss\n    server: 1.2.3.4\n    port: 443",
            "# profile-title: Test\nmixed-port: 7890\nrules:\n  - MATCH,DIRECT",
            "vless://11111111-1111-1111-1111-111111111111@example.com:443?security=tls#DE",
            "trojan://pass@example.com:443#Node\nss://YWVz@1.2.3.4:8388#Node2",
            "hysteria2://secret@example.com:443#Hy2",
            "tuic://uuid:pass@example.com:443#Tuic",
        )
        for (payload in valid) {
            assertTrue("Expected valid YAML/share payload", TvWebImportServer.isValidImportYaml(payload))
        }

        val invalid = listOf(
            "",
            "   \n\t  ",
            "just some random text without structure",
            "javascript:alert(1)",
            "<html><body>not yaml</body></html>",
            "<!DOCTYPE html><html></html>",
            "<script>alert(1)</script>",
            "<svg onload=alert(1)>",
            "<?xml version=\"1.0\"?><root/>",
            "proxies:\n  - name: bad\u0000null",
            "proxies:\n  - name: bad\u0007bell",
            "proxies:\n" + "a".repeat(TvWebImportServer.MAX_YAML_BYTES + 1),
        )
        for (payload in invalid) {
            assertFalse("Expected invalid YAML/share payload: ${payload.take(40)}", TvWebImportServer.isValidImportYaml(payload))
        }
    }

    @Test
    fun sessionTtlAndInvalidTokenRateLimitingBehaveDeterministically() {
        val clock = AtomicLong(1_000_000L)
        val server = createServer(nowMs = clock)

        // Uninitialized session is considered expired until touched/started
        assertTrue(server.isSessionExpired())

        server.touchSession()
        assertFalse(server.isSessionExpired())

        // Still valid just before SESSION_TTL_MS
        clock.addAndGet(TvWebImportServer.SESSION_TTL_MS - 1L)
        assertFalse(server.isSessionExpired())

        // Touching extends TTL from the new activity timestamp
        server.touchSession()
        clock.addAndGet(TvWebImportServer.SESSION_TTL_MS - 1L)
        assertFalse(server.isSessionExpired())

        // Reaching SESSION_TTL_MS expires the session
        clock.addAndGet(1L)
        assertTrue(server.isSessionExpired())

        // Invalid token counter trips exactly at MAX_INVALID_TOKEN_ATTEMPTS
        for (attempt in 1 until TvWebImportServer.MAX_INVALID_TOKEN_ATTEMPTS) {
            assertFalse("Attempt $attempt should not trip limit", server.recordInvalidTokenAttempt())
            assertEquals(attempt, server.currentInvalidTokenAttempts())
        }
        assertTrue(
            "Attempt ${TvWebImportServer.MAX_INVALID_TOKEN_ATTEMPTS} must trip limit",
            server.recordInvalidTokenAttempt(),
        )
        assertEquals(TvWebImportServer.MAX_INVALID_TOKEN_ATTEMPTS, server.currentInvalidTokenAttempts())

        // Valid request resets the counter
        server.resetInvalidTokenAttempts()
        assertEquals(0, server.currentInvalidTokenAttempts())
        assertFalse(server.recordInvalidTokenAttempt())
    }

    @Test
    fun buildHtmlResponseHeadersIncludesCspAndHardeningHeaders() {
        val server = createServer()
        val okHeaders = server.buildHtmlResponseHeaders(200, 42)
        assertTrue(okHeaders.startsWith("HTTP/1.1 200 OK\r\n"))
        assertTrue(okHeaders.contains("Content-Length: 42\r\n"))
        assertTrue(
            okHeaders.contains(
                "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; form-action 'self'\r\n",
            ),
        )
        assertTrue(okHeaders.contains("Cache-Control: no-store\r\n"))
        assertTrue(okHeaders.contains("X-Content-Type-Options: nosniff\r\n"))
        assertTrue(okHeaders.contains("Referrer-Policy: no-referrer\r\n"))
        assertTrue(okHeaders.contains("X-Frame-Options: DENY\r\n"))
        assertTrue(okHeaders.endsWith("\r\n\r\n"))

        val badReqHeaders = server.buildHtmlResponseHeaders(400, 10)
        assertTrue(badReqHeaders.startsWith("HTTP/1.1 400 Bad Request\r\n"))
        assertTrue(badReqHeaders.contains("Content-Security-Policy: ${TvWebImportServer.CSP_HEADER_VALUE}\r\n"))

        val methodNotAllowed = server.buildHtmlResponseHeaders(405, 10)
        assertTrue(methodNotAllowed.startsWith("HTTP/1.1 405 Method Not Allowed\r\n"))
    }
}
