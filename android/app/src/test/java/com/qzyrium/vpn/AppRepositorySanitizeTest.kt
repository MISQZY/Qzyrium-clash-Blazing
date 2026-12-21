package com.qzyrium.vpn

import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.data.AndroidBackupBundle
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppRepository.Companion.toSubscriptionUsage
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ProfileItem
import kotlinx.serialization.encodeToString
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
        assertEquals("warning", cleaned.logLevel)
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
            "a".repeat(128),
            "COM0",
            "COM10",
            "console",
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
            "a".repeat(129),
            "profile.yaml",
            "CON",
            "con",
            "PRN",
            "AUX",
            "Nul",
            "COM1",
            "com9",
            "LPT1",
            "lpt9",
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

    @Test
    fun androidBackupBundleCustomThemesRoundTripAndInvalidRejection() {
        val validTheme = CustomThemePack(
            id = "nord-frost",
            name = "Nord Frost",
            mode = "dark",
            colors = mapOf(
                "--background" to "#10141b",
                "--foreground" to "#eef2f6",
                "--primary" to "#88c0d0",
            ),
            builtIn = true, // must be forced to false on restore
        )
        val duplicateValidTheme = validTheme.copy(name = "Duplicate Ignored")
        val invalidIdTheme = CustomThemePack(
            id = "../escape",
            name = "Evil",
            mode = "dark",
            colors = mapOf("--primary" to "#fff"),
        )
        val builtInConflictTheme = CustomThemePack(
            id = "dark",
            name = "Override Dark",
            mode = "dark",
            colors = mapOf("--primary" to "#fff"),
        )
        val invalidTokenTheme = CustomThemePack(
            id = "bad-token",
            name = "Bad Token",
            mode = "dark",
            colors = mapOf("not-css-var" to "#fff"),
        )
        val controlCharTheme = CustomThemePack(
            id = "ctrl-theme",
            name = "Ctrl Theme",
            mode = "dark",
            colors = mapOf("--primary" to "#fff;\nbackground:url(evil)"),
        )
        val emptyColorsTheme = CustomThemePack(
            id = "empty-colors",
            name = "Empty",
            mode = "dark",
            colors = emptyMap(),
        )

        val bundle = AndroidBackupBundle(
            version = 1,
            settings = AppSettings(activeThemeId = "nord-frost"),
            customThemes = listOf(
                validTheme,
                duplicateValidTheme,
                invalidIdTheme,
                builtInConflictTheme,
                invalidTokenTheme,
                controlCharTheme,
                emptyColorsTheme,
            ),
        )
        val encoded = JsonFormats.Pretty.encodeToString(bundle)
        val decoded = JsonFormats.Pretty.decodeFromString<AndroidBackupBundle>(encoded)
        assertEquals(7, decoded.customThemes.size)

        val sanitized = AppRepository.sanitizeBackupCustomThemes(decoded.customThemes)
        assertEquals(1, sanitized.size)
        assertEquals("nord-frost", sanitized.first().id)
        assertEquals("Nord Frost", sanitized.first().name)
        assertFalse(sanitized.first().builtIn)
        assertEquals("#88c0d0", sanitized.first().colors["--primary"])

        // Backward compatibility: older backup JSON without customThemes defaults to emptyList()
        val legacyJson = """{"version":1,"exportedAt":1700000000000,"profiles":[]}"""
        val legacyDecoded = JsonFormats.Pretty.decodeFromString<AndroidBackupBundle>(legacyJson)
        assertTrue(legacyDecoded.customThemes.isEmpty())
    }

    @Test
    fun sanitizeGeoDownloadMirrorValidatesHttpsAndRejectsBlockedHosts() {
        assertEquals("", AppRepository.sanitizeGeoDownloadMirror(""))
        assertEquals("", AppRepository.sanitizeGeoDownloadMirror("   "))
        assertEquals(
            "https://ghproxy.net/",
            AppRepository.sanitizeGeoDownloadMirror("  https://ghproxy.net/  "),
        )
        assertEquals(
            "https://mirror.example.com/fetch?u={url}",
            AppRepository.sanitizeGeoDownloadMirror("https://mirror.example.com/fetch?u={url}"),
        )

        val rejected = listOf(
            "http://ghproxy.net/",
            "https://127.0.0.1/",
            "https://localhost/mirror/",
            "https://192.168.1.10/",
            "https://user:pass@mirror.example.com/",
            "ftp://mirror.example.com/",
            "not-a-url",
        )
        for (bad in rejected) {
            assertEquals("Expected mirror rejected: $bad", "", AppRepository.sanitizeGeoDownloadMirror(bad))
        }

        val cleanedSettings = AppRepository.sanitizeSettings(
            AppSettings(geoDownloadMirror = "https://127.0.0.1/evil/"),
        )
        assertEquals("", cleanedSettings.geoDownloadMirror)

        val keptSettings = AppRepository.sanitizeSettings(
            AppSettings(geoDownloadMirror = "https://ghproxy.net/"),
        )
        assertEquals("https://ghproxy.net/", keptSettings.geoDownloadMirror)
    }

    @Test
    fun profileItemMetadataPersistenceAndValidation() {
        val existingRule = CustomRuleItem(id = "r1", type = "DOMAIN", payload = "example.com", proxy = "DIRECT")
        val initialMeta = SubscriptionMetadataDto(
            title = "Provider Pro",
            upload = 100L,
            download = 200L,
            total = 10_000L,
            expire = 1_900_000_000L,
            updateInterval = 720,
            announce = "Welcome",
            supportUrl = "https://support.example.com/help",
            deviceStatus = "2 / 3 devices active",
            protocolsHidden = true,
            displayMode = "compact",
        )
        val created = AppRepository.buildProfileFromMetadata(
            id = "prof-1",
            resolvedName = "Provider Pro",
            cleanUrl = "https://sub.example.com/config",
            sendHwid = true,
            meta = initialMeta,
            headerLogo = "https://cdn.example.com/logo.png",
            headerBackground = null,
            existing = ProfileItem(id = "prof-1", name = "Old", customRules = listOf(existingRule)),
            updatedAtMs = 1_750_000_000_000L,
        )
        assertEquals(12, created.updateIntervalHours)
        assertEquals("https://support.example.com/help", created.supportUrl)
        assertEquals("2 / 3 devices active", created.deviceStatus)
        assertTrue(created.protocolsHidden)
        assertEquals("compact", created.displayMode)
        assertEquals(1, created.customRules.size)

        // JSON round-trip preserves all 5 new provider metadata fields
        val encoded = JsonFormats.Pretty.encodeToString(created)
        val roundTripped = JsonFormats.Pretty.decodeFromString<ProfileItem>(encoded)
        assertEquals(created, roundTripped)

        // Refresh with insecure supportUrl & omitted updateInterval/deviceStatus:
        // preserves existing updateIntervalHours, rejects unsafe supportUrl, clears stale deviceStatus
        val refreshed = AppRepository.buildProfileFromMetadata(
            id = "prof-1",
            resolvedName = "Provider Pro",
            cleanUrl = "https://sub.example.com/config",
            sendHwid = true,
            meta = SubscriptionMetadataDto(
                updateInterval = null,
                supportUrl = "http://insecure.example.com/help",
                deviceStatus = null,
                protocolsHidden = false,
                displayMode = null,
            ),
            headerLogo = null,
            headerBackground = null,
            existing = created,
            updatedAtMs = 1_750_010_000_000L,
        )
        assertEquals(12, refreshed.updateIntervalHours)
        assertNull(refreshed.supportUrl)
        assertNull(refreshed.deviceStatus)
        assertFalse(refreshed.protocolsHidden)
        assertNull(refreshed.displayMode)
        assertEquals(1, refreshed.customRules.size)

        // Fallback header parsing extracts new provider metadata headers safely
        val fallbackMeta = AppRepository.fallbackSubscriptionMetadata(
            mapOf(
                "profile-update-interval" to "6",
                "support-url" to "https://t.me/qzyrium_support",
                "device-status" to "Device limit reached",
                "protocols-hidden" to "true",
                "display-mode" to "cards",
            ),
        )
        assertEquals(360, fallbackMeta.updateInterval)
        assertEquals("https://t.me/qzyrium_support", fallbackMeta.supportUrl)
        assertEquals("Device limit reached", fallbackMeta.deviceStatus)
        assertEquals(true, fallbackMeta.protocolsHidden)
        assertEquals("cards", fallbackMeta.displayMode)

        // Legacy ProfileItem JSON without the 5 new fields decodes with safe defaults
        val legacyProfileJson = """{"id":"legacy-1","name":"Legacy"}"""
        val legacyProfile = JsonFormats.Pretty.decodeFromString<ProfileItem>(legacyProfileJson)
        assertNull(legacyProfile.updateIntervalHours)
        assertNull(legacyProfile.supportUrl)
        assertNull(legacyProfile.deviceStatus)
        assertFalse(legacyProfile.protocolsHidden)
        assertNull(legacyProfile.displayMode)
    }

    @Test
    fun updateIntervalMinutesToHoursMatchesRustAndFallback() {
        // Fallback converts header hours -> minutes to match Rust parseSubscriptionMetadata
        val fallbackMeta = AppRepository.fallbackSubscriptionMetadata(
            mapOf("profile-update-interval" to "12"),
        )
        assertEquals(720, fallbackMeta.updateInterval)

        val fromFallback = AppRepository.buildProfileFromMetadata(
            id = "p-fallback",
            resolvedName = "Fallback",
            cleanUrl = "https://sub.example.com/sub",
            sendHwid = false,
            meta = fallbackMeta,
            headerLogo = null,
            headerBackground = null,
            existing = null,
        )
        assertEquals(12, fromFallback.updateIntervalHours)

        // Rust returns minutes directly (720 min -> 12 hours; sub-hour rounds up to 1 hour)
        val fromRust = AppRepository.buildProfileFromMetadata(
            id = "p-rust",
            resolvedName = "Rust",
            cleanUrl = "https://sub.example.com/sub",
            sendHwid = false,
            meta = SubscriptionMetadataDto(updateInterval = 720),
            headerLogo = null,
            headerBackground = null,
            existing = null,
        )
        assertEquals(12, fromRust.updateIntervalHours)

        val subHour = AppRepository.buildProfileFromMetadata(
            id = "p-subhour",
            resolvedName = "SubHour",
            cleanUrl = "https://sub.example.com/sub",
            sendHwid = false,
            meta = SubscriptionMetadataDto(updateInterval = 1),
            headerLogo = null,
            headerBackground = null,
            existing = null,
        )
        assertEquals(1, subHour.updateIntervalHours)

        val invalidZero = AppRepository.buildProfileFromMetadata(
            id = "p-zero",
            resolvedName = "Zero",
            cleanUrl = "https://sub.example.com/sub",
            sendHwid = false,
            meta = SubscriptionMetadataDto(updateInterval = 0),
            headerLogo = null,
            headerBackground = null,
            existing = null,
        )
        assertNull(invalidZero.updateIntervalHours)

        val invalidOutOfRange = AppRepository.fallbackSubscriptionMetadata(
            mapOf("profile-update-interval" to "99999"),
        )
        assertNull(invalidOutOfRange.updateInterval)

        assertEquals(100L * 1024L * 1024L, AppRepository.MAX_BACKUP_IMPORT_BYTES)
    }
}
