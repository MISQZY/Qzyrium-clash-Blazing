package com.qzyrium.vpn

import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.data.AndroidBackupBundle
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.ThemePreference
import kotlinx.serialization.encodeToString
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import javax.crypto.SecretKeyFactory
import javax.crypto.spec.PBEKeySpec

class EncryptedBackupTest {

    @Test
    fun encryptAndDecryptBackupRoundTripAndRejectWrongPassword() {
        val plain = """{"format":"qzyrium-backup","version":1,"settings":{},"profiles":[]}"""
        assertFalse(NativeCore.isEncryptedBackupJson(plain))

        val encrypted = NativeCore.safeEncryptBackupJson(plain, "strong-passphrase").getOrThrow()
        assertTrue(NativeCore.isEncryptedBackupJson(encrypted))
        assertFalse(encrypted.contains(""""format":"qzyrium-backup""""))

        val decrypted = NativeCore.safeDecryptBackupJson(encrypted, "strong-passphrase").getOrThrow()
        assertEquals(plain, decrypted)

        val wrong = NativeCore.safeDecryptBackupJson(encrypted, "wrong-passphrase")
        assertTrue(wrong.isFailure)
        assertTrue(wrong.exceptionOrNull()?.message?.contains("Incorrect backup password") == true)

        val empty = NativeCore.safeDecryptBackupJson(encrypted, "")
        assertTrue(empty.isFailure)
        assertTrue(empty.exceptionOrNull()?.message?.contains("requires a password") == true)
    }

    @Test
    fun pureJvmPbkdf2MatchesRfcVectorsAndJcaSecretKeyFactoryBitForBit() {
        // Known PBKDF2-HMAC-SHA256 test vectors (password="password", salt="salt")
        fun hexToBytes(hex: String): ByteArray =
            hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

        val v1 = NativeCore.pbkdf2HmacSha256(
            "password".toByteArray(Charsets.UTF_8),
            "salt".toByteArray(Charsets.UTF_8),
            iterations = 1,
            keyLenBytes = 32,
        )
        assertArrayEquals(
            hexToBytes("120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"),
            v1,
        )

        val v2 = NativeCore.pbkdf2HmacSha256(
            "password".toByteArray(Charsets.UTF_8),
            "salt".toByteArray(Charsets.UTF_8),
            iterations = 2,
            keyLenBytes = 32,
        )
        assertArrayEquals(
            hexToBytes("ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"),
            v2,
        )

        val v4096 = NativeCore.pbkdf2HmacSha256(
            "password".toByteArray(Charsets.UTF_8),
            "salt".toByteArray(Charsets.UTF_8),
            iterations = 4096,
            keyLenBytes = 32,
        )
        assertArrayEquals(
            hexToBytes("c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"),
            v4096,
        )

        // Compare bit-for-bit against JCA PBKDF2WithHmacSHA256 (multi-block 48 bytes as well)
        val salt = byteArrayOf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16)
        val pw = "qzyrium-pbkdf2-test-key"
        val factory = SecretKeyFactory.getInstance("PBKDF2WithHmacSHA256")
        val jcaBytes = factory.generateSecret(PBEKeySpec(pw.toCharArray(), salt, 10_000, 384)).encoded
        val pureBytes = NativeCore.pbkdf2HmacSha256(pw.toByteArray(Charsets.UTF_8), salt, 10_000, 48)
        assertArrayEquals(jcaBytes, pureBytes)
    }

    @Test
    fun parseBackupBundleRejectsEmptyAndUnrelatedJsonWithoutMutating() {
        val invalidPayloads = listOf(
            "{}",
            "[]",
            "not-json",
            """{"version":1}""",
            """{"format":"qzyrium-android-backup","version":2,"profiles":[]}""",
            """{"format":"qzyrium-backup","version":2,"settings":{},"profiles":[]}""",
            """{"format":"other-app-backup","version":1,"settings":{},"profiles":[]}""",
            // Custom theme JSON must never be accepted as a backup
            """{"id":"nord","name":"Nord","mode":"dark","colors":{"--primary":"#88c0d0"}}""",
            """{"format":"qzyrium-android-backup","version":1,"profiles":"not-an-array"}""",
            """{"format":"qzyrium-android-backup","version":1,"settings":123}""",
        )
        for (raw in invalidPayloads) {
            try {
                AppRepository.parseBackupBundle(raw)
                fail("Expected Invalid Qzyrium backup format for: $raw")
            } catch (e: IllegalArgumentException) {
                assertEquals("Invalid Qzyrium backup format", e.message)
            }
        }
    }

    @Test
    fun parseBackupBundleAcceptsAndroidLegacyAndDesktopFormats() {
        // 1. Android backup bundle with explicit format
        val androidBundle = AndroidBackupBundle(
            settings = AppSettings(language = "en", mixedPort = 7999, controllerPort = 9199),
            activeProfileId = "p1",
            profiles = listOf(
                com.qzyrium.vpn.data.ProfileItem(id = "p1", name = "Mobile Profile"),
            ),
            profileContents = mapOf("p1" to "proxies: []\nrules:\n  - MATCH,DIRECT\n"),
        )
        val encodedAndroid = JsonFormats.Pretty.encodeToString(androidBundle)
        assertTrue(encodedAndroid.contains(""""format": "qzyrium-android-backup""""))
        val parsedAndroid = AppRepository.parseBackupBundle(encodedAndroid)
        assertEquals(AppRepository.ANDROID_BACKUP_FORMAT, parsedAndroid.format)
        assertEquals(1, parsedAndroid.profiles.size)
        assertEquals("Mobile Profile", parsedAndroid.profiles.first().name)
        assertEquals(7999, parsedAndroid.settings.mixedPort)

        // 2. Legacy Android backup (no format field, explicit version: 1 + profiles)
        val legacyJson = """{"version":1,"exportedAt":1700000000000,"profiles":[{"id":"leg-1","name":"Legacy"}]}"""
        val parsedLegacy = AppRepository.parseBackupBundle(legacyJson)
        assertEquals(1, parsedLegacy.profiles.size)
        assertEquals("Legacy", parsedLegacy.profiles.first().name)

        // 3. Desktop Qzyrium backup (`format == "qzyrium-backup"`, nested settings, `themes`)
        val desktopJson = """
            {
              "format": "qzyrium-backup",
              "version": 1,
              "exportedAt": "2026-01-01T00:00:00Z",
              "appVersion": "0.3.0",
              "settings": {
                "activeProfileId": "desk-1",
                "selectedGroupProxies": { "Proxy": "DE-01" },
                "general": {
                  "language": "en",
                  "theme": "ocean-light",
                  "delayTestUrl": "https://cp.cloudflare.com/generate_204",
                  "delayTestTimeout": 3500,
                  "userAgent": "QzyriumDesktop/1.0",
                  "autoUpdateProfiles": true,
                  "backgroundEnabled": false,
                  "backgroundBlur": 12
                },
                "kernel": {
                  "mode": "global",
                  "logLevel": "debug",
                  "mixedPort": 7891,
                  "controllerPort": 9091,
                  "allowLan": true,
                  "ipv6": true,
                  "tun": { "enable": true },
                  "dns": { "enhanced-mode": "fake-ip" },
                  "sniffer": { "enable": false }
                }
              },
              "profiles": [
                {
                  "id": "desk-1",
                  "name": "Desktop Main",
                  "type": "remote",
                  "url": "https://sub.example.com/clash",
                  "updatedAt": 1750000000000,
                  "userInfo": { "upload": 10, "download": 20, "total": 1000, "expire": 1900000000 },
                  "interval": 720,
                  "sendHwid": true,
                  "announce": "Desktop announcement",
                  "supportUrl": "https://support.example.com/chat",
                  "protocolsHidden": true,
                  "displayMode": "compact"
                }
              ],
              "profileContents": {
                "desk-1": "proxies: []\nrules:\n  - MATCH,DIRECT\n"
              },
              "themes": [
                {
                  "id": "ocean-light",
                  "name": "Ocean Light",
                  "mode": "light",
                  "colors": {
                    "--background": "#f8fafc",
                    "--primary": "#0284c7"
                  }
                }
              ]
            }
        """.trimIndent()

        val parsedDesktop = AppRepository.parseBackupBundle(desktopJson)
        assertEquals("desk-1", parsedDesktop.activeProfileId)
        assertEquals("en", parsedDesktop.settings.language)
        assertEquals("ocean-light", parsedDesktop.settings.activeThemeId)
        assertEquals(ThemePreference.LIGHT, parsedDesktop.settings.theme)
        assertEquals(RoutingMode.GLOBAL, parsedDesktop.settings.mode)
        assertEquals("debug", parsedDesktop.settings.logLevel)
        assertEquals(7891, parsedDesktop.settings.mixedPort)
        assertEquals(9091, parsedDesktop.settings.controllerPort)
        assertTrue(parsedDesktop.settings.allowLan)
        assertTrue(parsedDesktop.settings.ipv6)
        assertTrue(parsedDesktop.settings.enableTun)
        assertTrue(parsedDesktop.settings.dnsOverrideEnabled)
        assertTrue(parsedDesktop.settings.dnsFakeIp)
        assertTrue(parsedDesktop.settings.snifferOverrideEnabled)
        assertFalse(parsedDesktop.settings.snifferEnabled)
        assertEquals(3500, parsedDesktop.settings.delayTestTimeoutMs)
        assertEquals("QzyriumDesktop/1.0", parsedDesktop.settings.userAgent)
        assertEquals("DE-01", parsedDesktop.settings.selectedGroupProxies["Proxy"])
        assertEquals(1, parsedDesktop.profiles.size)
        val dp = parsedDesktop.profiles.first()
        assertEquals("Desktop Main", dp.name)
        assertEquals(12, dp.updateIntervalHours)
        assertEquals("Desktop announcement", dp.announcement)
        assertEquals(1000L, dp.usage?.total)
        assertTrue(dp.protocolsHidden)
        assertEquals(1, parsedDesktop.customThemes.size)
        assertEquals("ocean-light", parsedDesktop.customThemes.first().id)
        assertEquals("#0284c7", parsedDesktop.customThemes.first().colors["--primary"])
        assertTrue(parsedDesktop.profileContents["desk-1"]?.contains("MATCH,DIRECT") == true)
    }

    @Test
    fun parseDesktopBackupConvertsUpdateIntervalMinutesToClampedHours() {
        val desktopJson = """
            {
              "format": "qzyrium-backup",
              "version": 1,
              "settings": {},
              "profiles": [
                { "id": "p-720", "name": "Twelve Hours", "updateInterval": 720 },
                { "id": "p-90", "name": "Round Up Two Hours", "interval": 90 },
                { "id": "p-1", "name": "Min Clamp One Hour", "updateInterval": 1 },
                { "id": "p-huge", "name": "Max Clamp 168h", "updateInterval": 99999 },
                { "id": "p-zero", "name": "Zero Disabled", "updateInterval": 0 },
                { "id": "p-explicit", "name": "Explicit Hours", "updateIntervalHours": 24, "updateInterval": 720 }
              ]
            }
        """.trimIndent()

        val parsed = AppRepository.parseBackupBundle(desktopJson)
        val byId = parsed.profiles.associateBy { it.id }
        assertEquals(12, byId["p-720"]?.updateIntervalHours)
        assertEquals(2, byId["p-90"]?.updateIntervalHours)
        assertEquals(1, byId["p-1"]?.updateIntervalHours)
        assertEquals(168, byId["p-huge"]?.updateIntervalHours)
        assertEquals(null, byId["p-zero"]?.updateIntervalHours)
        assertEquals(24, byId["p-explicit"]?.updateIntervalHours)
    }

    @Test
    fun encryptedBackupErrorsLocalizeToRussian() {
        val cases = mapOf(
            "Encrypted backup requires a password" to
                "Эта резервная копия зашифрована. Введите пароль перед восстановлением.",
            "Incorrect backup password or corrupted encrypted backup" to
                "Неверный пароль резервной копии или файл повреждён.",
            "Invalid encrypted Qzyrium backup format" to
                "Некорректный формат зашифрованной резервной копии Qzyrium",
            "Unsupported encrypted backup format or version" to
                "Неподдерживаемый формат или версия зашифрованной резервной копии",
            "Unsupported encrypted backup cipher or KDF" to
                "Неподдерживаемый алгоритм шифрования или KDF в резервной копии",
            "Invalid PBKDF2 iteration count in encrypted backup" to
                "Некорректное число итераций PBKDF2 в зашифрованной резервной копии",
            "Invalid salt length in encrypted backup" to
                "Некорректная длина соли в зашифрованной резервной копии",
            "Invalid nonce length in encrypted backup" to
                "Некорректная длина nonce в зашифрованной резервной копии",
            "Backup JSON exceeds 100 MiB size limit" to
                "Размер резервной копии превышает лимит 100 МБ",
            "Encrypted backup payload exceeds 100 MiB size limit" to
                "Размер резервной копии превышает лимит 100 МБ",
            "Invalid Qzyrium backup format" to
                "Некорректный формат резервной копии Qzyrium",
        )
        for ((en, ru) in cases) {
            assertEquals("Localization mismatch for: $en", ru, NativeCore.localizeCoreError(en, isRu = true))
        }
    }
}
