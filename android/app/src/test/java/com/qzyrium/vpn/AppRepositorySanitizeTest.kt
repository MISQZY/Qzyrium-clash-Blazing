package com.qzyrium.vpn

import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppRepository.Companion.toSubscriptionUsage
import com.qzyrium.vpn.data.AppSettings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class AppRepositorySanitizeTest {

    @Test
    fun sanitizeSettingsClampsPortsResolvesCollisionSanitizesHeadersAndCapsMap() {
        val oversizedProxies = (1..150).associate { "Group-$it" to "Node-$it" }
        val dirty = AppSettings(
            mixedPort = 80, // below 1024 -> clamped to 1024
            controllerPort = 500, // below 1024 -> clamped to 1024 -> collides -> bumped to 1025
            logLevel = "VERBOSE",
            userAgent = "\r\n\t\u041F\u0440\u0438\u0432\u0435\u0442", // non-ASCII + CRLF -> fallback
            delayTestUrl = "https://127.0.0.1/generate_204",
            delayTestTimeoutMs = 999_999,
            backgroundBlur = 999,
            selectedGroupProxies = oversizedProxies,
            customBackgroundPath = "/etc/passwd",
        )

        val cleaned = AppRepository.sanitizeSettings(dirty) { path ->
            if (path.startsWith("/confined/")) path else null
        }

        assertEquals(1024, cleaned.mixedPort)
        assertEquals(1025, cleaned.controllerPort)
        assertEquals("info", cleaned.logLevel)
        assertEquals("clash.meta/qzyrium", cleaned.userAgent)
        assertEquals("https://www.gstatic.com/generate_204", cleaned.delayTestUrl)
        assertEquals(30_000, cleaned.delayTestTimeoutMs)
        assertEquals(MAX_BACKGROUND_BLUR, cleaned.backgroundBlur)
        assertEquals(100, cleaned.selectedGroupProxies.size)
        assertNull(cleaned.customBackgroundPath)

        // Upper boundary collision: both at 65535 -> controllerPort moves down to 65534
        val upperCollision = AppRepository.sanitizeSettings(
            AppSettings(
                mixedPort = 70_000,
                controllerPort = 80_000,
                userAgent = "CustomAgent/1.0\r\nInjected: yes",
                delayTestUrl = "https://cp.cloudflare.com/generate_204",
                backgroundBlur = -10,
                customBackgroundPath = "/confined/bg.png",
            ),
        ) { path -> if (path.startsWith("/confined/")) path else null }

        assertEquals(65535, upperCollision.mixedPort)
        assertEquals(65534, upperCollision.controllerPort)
        // CRLF stripped to printable ASCII
        assertFalse(upperCollision.userAgent.contains('\r'))
        assertFalse(upperCollision.userAgent.contains('\n'))
        assertEquals("https://cp.cloudflare.com/generate_204", upperCollision.delayTestUrl)
        assertEquals(0, upperCollision.backgroundBlur)
        assertEquals("/confined/bg.png", upperCollision.customBackgroundPath)

        // Credentials or non-HTTP scheme in delayTestUrl -> fallback
        assertEquals(
            "https://www.gstatic.com/generate_204",
            AppRepository.sanitizeDelayTestUrl("https://user:pass@example.com/204"),
        )
        assertEquals(
            "https://www.gstatic.com/generate_204",
            AppRepository.sanitizeDelayTestUrl("ftp://example.com/204"),
        )
    }

    @Test
    fun isSafeIdAcceptsValidIdentifiersAndRejectsTraversalAndControlChars() {
        val valid = listOf(
            "550e8400-e29b-41d4-a716-446655440000",
            "arctic-ocean_2",
            "A",
            "a".repeat(64),
        )
        for (id in valid) {
            assertTrue("Expected valid ID: $id", AppRepository.isSafeId(id))
        }

        val invalid = listOf(
            "",
            "..",
            "../secret",
            "a/b",
            "a\\b",
            "has space",
            "id\nnewline",
            "id\u0000null",
            "a".repeat(65),
            "profile.yaml",
        )
        for (id in invalid) {
            assertFalse("Expected invalid ID: $id", AppRepository.isSafeId(id))
        }
    }

    @Test
    fun fallbackParseThemePackJsonValidatesConflictsTokensAndRoundTrips() {
        val validJson = """
            {
              "id": "midnight-cyan",
              "name": "Midnight Cyan",
              "base": "dark",
              "tokens": {
                "--background": "#0a0f18",
                "--foreground": "#f0f4f8",
                "--primary": "#38bdf8"
              }
            }
        """.trimIndent()
        val parsed = AppRepository.fallbackParseThemePackJson(validJson)
        assertEquals("midnight-cyan", parsed.id)
        assertEquals("Midnight Cyan", parsed.name)
        assertEquals("dark", parsed.mode)
        assertFalse(parsed.builtIn)
        assertEquals(3, parsed.colors.size)
        assertEquals("#38bdf8", parsed.colors["--primary"])

        val invalidPayloads = listOf(
            // Built-in ID conflict
            """{"id":"dark","name":"Dark Copy","mode":"dark","colors":{"--primary":"#fff"}}""",
            """{"id":"LIGHT","name":"Light Copy","mode":"light","colors":{"--primary":"#fff"}}""",
            """{"id":"system","name":"System Copy","mode":"dark","colors":{"--primary":"#fff"}}""",
            // Unsafe ID
            """{"id":"../evil","name":"Evil","mode":"dark","colors":{"--primary":"#fff"}}""",
            // Invalid token key
            """{"id":"custom-1","name":"Bad Key","mode":"dark","colors":{"primary":"#fff"}}""",
            """{"id":"custom-1","name":"Bad Chars","mode":"dark","colors":{"--bad_key":"#fff"}}""",
            // Control char in value
            """{"id":"custom-1","name":"Ctrl","mode":"dark","colors":{"--primary":"#fff\u0007"}}""",
            // Empty tokens
            """{"id":"custom-1","name":"Empty","mode":"dark","colors":{}}""",
            // Missing name
            """{"id":"custom-1","name":"","mode":"dark","colors":{"--primary":"#fff"}}""",
        )
        for (raw in invalidPayloads) {
            try {
                AppRepository.fallbackParseThemePackJson(raw)
                fail("Expected exception for invalid theme JSON: $raw")
            } catch (_: IllegalArgumentException) {
                // expected
            } catch (_: IllegalStateException) {
                // expected
            }
        }
    }

    @Test
    fun fallbackSubscriptionMetadataNormalizesExpireAndExtractsCommentLogo() {
        // Millisecond expire timestamp is normalized to seconds
        val msExpire = 1_800_000_000_000L
        val headers = mapOf(
            "subscription-userinfo" to "upload=1024; download=2048; total=1048576; expire=$msExpire",
            "profile-title" to "My Provider",
            "announce" to "Maintenance tonight",
            "profile-logo" to "https://cdn.example.com/logo.png",
            "profile-background" to "http://insecure.example.com/bg.png", // must be rejected
        )
        val meta = AppRepository.fallbackSubscriptionMetadata(headers)
        assertEquals("My Provider", meta.title)
        assertEquals("Maintenance tonight", meta.announce)
        assertEquals("https://cdn.example.com/logo.png", meta.profileLogo)
        assertNull(meta.profileBackground)

        val usage = meta.toSubscriptionUsage()
        assertNotNull(usage)
        assertEquals(1024L, usage?.upload)
        assertEquals(2048L, usage?.download)
        assertEquals(3072L, usage?.used)
        assertEquals(1048576L, usage?.total)
        assertEquals(1_800_000_000L, usage?.expire)

        // Already-in-seconds expire stays untouched
        val secMeta = SubscriptionMetadataDto(upload = 0L, download = 0L, total = 0L, expire = 1_800_000_000L)
        assertEquals(1_800_000_000L, secMeta.toSubscriptionUsage()?.expire)

        // All zero and no expire returns null
        assertNull(SubscriptionMetadataDto(upload = 0L, download = 0L, total = 0L, expire = 0L).toSubscriptionUsage())

        // Base64 headers are skipped by plainHeader fallback
        val b64Headers = mapOf("profile-title" to "base64:VGVzdA==")
        assertNull(AppRepository.fallbackSubscriptionMetadata(b64Headers).title)

        // YAML comment logo extraction
        val validYaml = """
            # profile-title: Demo
            # profile-logo: https://cdn.example.com/icon.png
            proxies: []
        """.trimIndent()
        assertEquals("https://cdn.example.com/icon.png", AppRepository.extractYamlCommentLogo(validYaml))

        val dataUriYaml = "# profile-icon: data:image/png;base64,iVBORw0KGgo=\nproxies: []"
        assertEquals("data:image/png;base64,iVBORw0KGgo=", AppRepository.extractYamlCommentLogo(dataUriYaml))

        val blockedYaml = "# profile-logo: https://127.0.0.1/icon.png\nproxies: []"
        assertNull(AppRepository.extractYamlCommentLogo(blockedYaml))
    }
}
