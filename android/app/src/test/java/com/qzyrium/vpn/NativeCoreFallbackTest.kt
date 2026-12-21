package com.qzyrium.vpn

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class NativeCoreFallbackTest {

    @Test
    fun buildFallbackConfigStripsBomAndSecuritySensitiveTopLevelBlocks() {
        val rawYaml = "\uFEFF" + """
            mixed-port: 7890
            external-controller: 0.0.0.0:9090
            external-ui: /tmp/ui
            secret: "leaked-secret"
            authentication:
              - "user:pass"
            tun:
              enable: true
              stack: system
              auto-route: true
            listeners:
              - name: evil
                type: mixed
                port: 1080
            tunnels:
              - tcp,127.0.0.1:6553,114.114.114.114:53,PROXY
            proxies:
              - name: Node-1
                type: ss
                server: example.com
                port: 443
            proxy-groups:
              - name: PROXY
                type: select
                proxies:
                  - Node-1
            rules:
              - DOMAIN-SUFFIX,example.com,PROXY
              - MATCH,DIRECT
        """.trimIndent()

        val rendered = NativeCore.buildFallbackConfig(
            profileYaml = rawYaml,
            mixedPort = 7895,
            controllerPort = 9095,
            logLevel = "WARNING",
        )

        assertFalse("Rendered YAML must not start with BOM", rendered.startsWith("\uFEFF"))
        assertTrue(rendered.contains("mixed-port: 7895"))
        assertTrue(rendered.contains("external-controller: 127.0.0.1:9095"))
        assertTrue(rendered.contains("log-level: warning"))
        assertTrue(rendered.contains("tun:\n  enable: false") || rendered.contains("tun:\r\n  enable: false"))

        // Sensitive keys and their indented child lines from the untrusted profile must be stripped.
        assertFalse(rendered.contains("0.0.0.0:9090"))
        assertFalse(rendered.contains("leaked-secret"))
        assertFalse(rendered.contains("authentication:"))
        assertFalse(rendered.contains("user:pass"))
        assertFalse(rendered.contains("stack: system"))
        assertFalse(rendered.contains("auto-route: true"))
        assertFalse(rendered.contains("listeners:"))
        assertFalse(rendered.contains("name: evil"))
        assertFalse(rendered.contains("tunnels:"))
        assertFalse(rendered.contains("114.114.114.114"))
        assertFalse(rendered.contains("external-ui:"))

        // Legitimate profile sections must survive intact.
        assertTrue(rendered.contains("proxies:"))
        assertTrue(rendered.contains("name: Node-1"))
        assertTrue(rendered.contains("proxy-groups:"))
        assertTrue(rendered.contains("DOMAIN-SUFFIX,example.com,PROXY"))
        assertTrue(rendered.contains("MATCH,DIRECT"))
    }

    @Test
    fun buildFallbackConfigAppliesMobilePowerSaveAndClampsAutoGroups() {
        val rawYaml = """
            find-process-mode: strict
            geodata-loader: standard
            geo-auto-update: true
            tcp-concurrent: true
            keep-alive-idle: 15
            keep-alive-interval: 10
            proxies:
              - name: N1
                type: ss
            proxy-groups:
              - name: PROXY
                type: select
                proxies:
                  - AUTO
                  - N1
              - name: AUTO
                type: url-test
                url: https://www.gstatic.com/generate_204
                interval: 120
                lazy: false
                proxies:
                  - N1
              - name: FB
                type: fallback
                interval: 300
                proxies:
                  - N1
              - name: LB
                type: load-balance
                interval: 2400
                proxies:
                  - N1
            rules:
              - MATCH,PROXY
        """.trimIndent()

        val rendered = NativeCore.buildFallbackConfig(
            profileYaml = rawYaml,
            mixedPort = 7895,
            controllerPort = 9095,
            logLevel = "warning",
            autoTestIntervalSec = 1800,
        )

        assertTrue(rendered.contains("find-process-mode: off"))
        assertTrue(rendered.contains("geodata-loader: memconservative"))
        assertTrue(rendered.contains("geo-auto-update: false"))
        assertTrue(rendered.contains("tcp-concurrent: false"))
        assertTrue(rendered.contains("keep-alive-idle: 600"))
        assertTrue(rendered.contains("keep-alive-interval: 60"))
        assertFalse(rendered.contains("find-process-mode: strict"))
        assertFalse(rendered.contains("tcp-concurrent: true"))
        assertFalse(rendered.contains("lazy: false"))
        assertFalse(rendered.contains("interval: 120"))
        assertFalse(rendered.contains("interval: 300"))
        assertTrue(rendered.contains("interval: 1800"))
        assertTrue(rendered.contains("interval: 2400"))
        assertTrue(rendered.contains("lazy: true"))
    }

    @Test
    fun buildFallbackConfigRejectsJsonOrFlowRootMappings() {
        val inputs = listOf(
            """{"mixed-port": 7890, "proxies": []}""",
            "\uFEFF" + """{"external-controller":"0.0.0.0:9090"}""",
            "# comment\n---\n{proxies: []}",
        )
        for (yaml in inputs) {
            try {
                NativeCore.buildFallbackConfig(yaml, 7895, 9095)
                fail("Expected IllegalArgumentException for flow/JSON YAML: $yaml")
            } catch (e: IllegalArgumentException) {
                assertTrue(e.message.orEmpty().contains("Flow/JSON"))
            }
        }
    }

    @Test
    fun parseLogfmtFastHandlesQuotedEscapesAndNormalizesLevels() {
        val quoted = NativeCore.parseLogfmtFast(
            """time="2026-01-01T12:00:00Z" level=warning msg="dial \"example.com\" via \\proxy\nline2"""",
        )
        assertEquals("warning", quoted.level)
        assertEquals("dial \"example.com\" via \\proxy\nline2", quoted.message)

        val trace = NativeCore.parseLogfmtFast("""level=trace msg="hello world"""")
        assertEquals("debug", trace.level)
        assertEquals("hello world", trace.message)

        val fatal = NativeCore.parseLogfmtFast("""level=fatal msg="bind failed"""")
        assertEquals("error", fatal.level)
        assertEquals("bind failed", fatal.message)

        val unquoted = NativeCore.parseLogfmtFast("""level=info msg=connected ok""")
        assertEquals("info", unquoted.level)
        assertEquals("connected ok", unquoted.message)

        val fallback = NativeCore.parseLogfmtFast("raw log line level=error something failed")
        assertEquals("error", fallback.level)
        assertEquals("raw log line level=error something failed", fallback.message)

        val empty = NativeCore.parseLogfmtFast("   ")
        assertNull(empty.level)
        assertEquals("", empty.message)
    }

    @Test
    fun fallbackParseBaseRulesFromYamlCountsDuplicateOccurrencesAndParsesMatch() {
        val yaml = """
            proxies:
              - name: ProxyA
            rules:
              # comment line
              - DOMAIN-SUFFIX,example.com,PROXY
              - 'IP-CIDR,192.168.0.0/16,DIRECT,no-resolve'
              - DOMAIN-SUFFIX,example.com,PROXY
              - "MATCH,PROXY"
            dns:
              - should-not-be-parsed
        """.trimIndent()

        val rules = NativeCore.fallbackParseBaseRulesFromYaml(yaml)
        assertEquals(4, rules.size)

        assertEquals("DOMAIN-SUFFIX", rules[0].ruleType)
        assertEquals("example.com", rules[0].payload)
        assertEquals("PROXY", rules[0].proxy)
        assertEquals(0, rules[0].sourceOccurrence)
        assertFalse(rules[0].isCustom)

        assertEquals("IP-CIDR", rules[1].ruleType)
        assertEquals("192.168.0.0/16", rules[1].payload)
        assertEquals("DIRECT", rules[1].proxy)
        assertEquals(listOf("no-resolve"), rules[1].additionalParams)
        assertEquals(0, rules[1].sourceOccurrence)

        // Second occurrence of identical rule increments sourceOccurrence
        assertEquals("DOMAIN-SUFFIX", rules[2].ruleType)
        assertEquals("example.com", rules[2].payload)
        assertEquals(1, rules[2].sourceOccurrence)
        assertNotEquals(rules[0].id, rules[2].id)

        // MATCH has empty payload and proxy in position 1
        assertEquals("MATCH", rules[3].ruleType)
        assertEquals("", rules[3].payload)
        assertEquals("PROXY", rules[3].proxy)
        assertTrue(rules[3].additionalParams.isEmpty())
    }

    @Test
    fun localizeCoreErrorCoversCoreThemeBackupBackgroundUpdaterAndVpnErrors() {
        val sampleErrors = listOf(
            // Core / Rules / Config
            "Payload is required",
            "Port collision: mixed-port and controller-port cannot both be 7895",
            "Failed to build VPN configuration from profile YAML.",
            "Invalid YAML: 'rules' must be a sequence",
            // Theme
            "Theme ID conflicts with built-in theme",
            "Theme pack must contain between 1 and 200 color tokens",
            "Invalid theme token key: bad_key",
            // Backup / Subscription
            "Backup file exceeds 20 MiB limit",
            "No active profile configured",
            "Only https:// subscription URLs are supported",
            "Subscription URL must start with https://",
            "Subscription blocked by security policy: Blocked host: localhost",
            // BackgroundImageManager
            "Image exceeds 15 MiB size limit",
            "SVG and HTML files are not supported as background images",
            "Image dimensions exceed limit",
            "Unable to decode image",
            "Unsupported or corrupt image format",
            // Updater
            "SHA-256 mismatch",
            "APK exceeds 250 MiB size limit",
            "Untrusted installer download host",
            "Empty installer body",
            // Geo / SafeImageLoader
            "Only https:// URLs are allowed",
            "Downloaded geodata file is too small",
            "Downloaded file is unexpectedly small (128 bytes)",
            "Blocked host: 127.0.0.1",
            // VPN service
            "Failed to establish Android TUN interface",
            "TUN bridge (libhev-socks5-tunnel.so) failed to start. Switch to Proxy mode in Settings.",
            "VPN core exited unexpectedly (code 137)",
            "VPN core exited during startup. Check Logs for details.",
        )

        for (err in sampleErrors) {
            // English returns verbatim
            assertEquals(err, NativeCore.localizeCoreError(err, isRu = false))

            // Russian returns a localized Cyrillic message distinct from raw English
            val ru = NativeCore.localizeCoreError(err, isRu = true)
            assertNotEquals("Expected RU translation for: $err", err, ru)
            assertTrue(
                "Expected Cyrillic characters in RU translation for '$err', got '$ru'",
                ru.any { it in '\u0400'..'\u04FF' },
            )
        }
    }

    @Test
    fun safeParseDeepLinkFallbackAcceptsValidSchemesAndRejectsUnsafeTargets() {
        val validClash = NativeCore.safeParseDeepLink(
            "clash://install-config?url=https%3A%2F%2Fsub.example.com%2Fprofile%3Ftoken%3Dabc&name=My+Profile",
        )
        assertNotNull(validClash)
        assertEquals("https://sub.example.com/profile?token=abc", validClash?.first)
        assertEquals("My Profile", validClash?.second)

        val validQzyrium = NativeCore.safeParseDeepLink(
            "qzyrium://install-config?url=https://provider.example.org/clash.yaml",
        )
        assertNotNull(validQzyrium)
        assertEquals("https://provider.example.org/clash.yaml", validQzyrium?.first)
        assertNull(validQzyrium?.second)

        val rejected = listOf(
            "",
            "http://install-config?url=https://example.com/sub",
            "evil://install-config?url=https://example.com/sub",
            "clash://user:pass@install-config?url=https://example.com/sub",
            "qzyrium://install-config?url=https://user:pass@example.com/sub",
            "qzyrium://install-config?url=http://example.com/sub",
            "clash://install-config?url=https://127.0.0.1/sub",
            "clash://install-config?url=https://localhost/sub",
            "clash://install-config?url=https://192.168.1.1/sub",
            "clash://install-config?url=https://10.0.0.1/sub",
            "clash://install-config?url=https://198.18.0.1/sub",
            "clash://install-config?url=https://[::1]/sub",
            "clash://install-config?name=MissingUrl",
        )
        for (bad in rejected) {
            assertNull("Expected deep link to be rejected: $bad", NativeCore.safeParseDeepLink(bad))
        }
    }
}
