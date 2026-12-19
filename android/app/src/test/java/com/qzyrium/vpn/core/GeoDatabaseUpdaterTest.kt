package com.qzyrium.vpn.core

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class GeoDatabaseUpdaterTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    @Test
    fun applyGeoMirrorHandlesEmptyPrefixAndTemplateAndRejectsUnsafeMirrors() {
        val baseUrl = GeoDatabaseKind.GEOIP.defaultUrl

        // Empty / whitespace mirror returns baseUrl unchanged
        assertEquals(baseUrl, GeoDatabaseUpdater.applyGeoMirror(baseUrl, "").getOrThrow())
        assertEquals(baseUrl, GeoDatabaseUpdater.applyGeoMirror(baseUrl, "   ").getOrThrow())

        // Prefix mirror (with and without trailing slash)
        assertEquals(
            "https://ghproxy.net/$baseUrl",
            GeoDatabaseUpdater.applyGeoMirror(baseUrl, "https://ghproxy.net/").getOrThrow(),
        )
        assertEquals(
            "https://ghproxy.net/$baseUrl",
            GeoDatabaseUpdater.applyGeoMirror(baseUrl, "https://ghproxy.net").getOrThrow(),
        )

        // {url} template mirror
        assertEquals(
            "https://mirror.example.com/fetch?target=$baseUrl",
            GeoDatabaseUpdater.applyGeoMirror(baseUrl, "https://mirror.example.com/fetch?target={url}").getOrThrow(),
        )
        assertEquals(
            "https://mirror.example.com/raw/$baseUrl",
            GeoDatabaseUpdater.applyGeoMirror(baseUrl, "https://mirror.example.com/raw/{url}").getOrThrow(),
        )

        // Rejected unsafe mirrors: HTTP downgrade, loopback, private LAN, IPv6 loopback, hex IP, credentials
        val rejectedMirrors = listOf(
            "http://ghproxy.net/",
            "http://mirror.example.com/{url}",
            "ftp://mirror.example.com/",
            "https://127.0.0.1/",
            "https://127.0.0.1:8443/{url}",
            "https://localhost/",
            "https://localhost./",
            "https://sub.localhost/{url}",
            "https://10.0.0.1/",
            "https://172.16.0.5/",
            "https://192.168.1.1/",
            "https://169.254.169.254/",
            "https://[::1]/",
            "https://[::1]/{url}",
            "https://0x7f000001/",
            "https://user:pass@ghproxy.net/",
        )
        for (bad in rejectedMirrors) {
            val res = GeoDatabaseUpdater.applyGeoMirror(baseUrl, bad)
            assertTrue("Expected mirror '$bad' to be rejected", res.isFailure)
        }
    }

    @Test
    fun rejectsUndersizedPayloadAndWritesValidGeoipAtomicallyWithMirror() = runBlocking {
        val runDir = tempFolder.newFolder("run")

        // Pre-seed an existing valid file to ensure failed updates leave it intact
        val existingBytes = ByteArray(GeoDatabaseUpdater.MIN_GEO_FILE_BYTES) { 0x11 }
        File(runDir, "Country.mmdb").writeBytes(existingBytes)

        // Undersized payload (< MIN_GEO_FILE_BYTES) must be rejected and not overwrite existing file
        val tinyPayload = ByteArray(GeoDatabaseUpdater.MIN_GEO_FILE_BYTES - 1) { 0x22 }
        val smallResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP,
            runDir = runDir,
            fetcher = { _, destFile, _ ->
                destFile.writeBytes(tinyPayload)
                SafeFileFetchResult.Ok(tinyPayload.size.toLong())
            },
        )
        assertTrue("Expected Error for undersized payload, got $smallResult", smallResult is GeoUpdateResult.Error)
        assertArrayEquals(existingBytes, File(runDir, "Country.mmdb").readBytes())
        assertEquals(0, runDir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty().size)

        // Valid payload must be written atomically to both Country.mmdb and country.mmdb
        val validPayload = ByteArray(GeoDatabaseUpdater.MIN_GEO_FILE_BYTES + 2048) { idx ->
            (idx and 0xFF).toByte()
        }
        val okResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP,
            runDir = runDir,
            fetcher = { _, destFile, _ ->
                destFile.writeBytes(validPayload)
                SafeFileFetchResult.Ok(validPayload.size.toLong())
            },
        )
        assertTrue("Expected Success, got $okResult", okResult is GeoUpdateResult.Success)
        val success = okResult as GeoUpdateResult.Success
        assertEquals(GeoDatabaseKind.GEOIP, success.kind)
        assertEquals(validPayload.size.toLong(), success.bytesWritten)
        assertFalse(success.usedProxyFallback)

        val capitalFile = File(runDir, "Country.mmdb")
        val lowerFile = File(runDir, "country.mmdb")
        assertTrue("Country.mmdb should exist", capitalFile.isFile)
        assertTrue("country.mmdb mirror should exist", lowerFile.isFile)
        assertArrayEquals(validPayload, capitalFile.readBytes())
        assertArrayEquals(validPayload, lowerFile.readBytes())

        // Ensure no leftover .tmp files remain
        val leftovers = runDir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty()
        assertEquals(0, leftovers.size)
    }

    @Test
    fun blockedByPolicyNeverFallsBackToProxyWhileNetworkErrorDoes() = runBlocking {
        val runDir = tempFolder.newFolder("run-fallback")
        val validPayload = ByteArray(GeoDatabaseUpdater.MIN_GEO_FILE_BYTES + 512) { 0x5A }

        // 1. BlockedByPolicy on direct fetch -> MUST NEVER call proxy
        val blockedCalls = mutableListOf<Int?>()
        val blockedResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP_DAT,
            runDir = runDir,
            proxyPort = 7895,
            fetcher = { _, _, proxyPort ->
                blockedCalls.add(proxyPort)
                SafeFileFetchResult.BlockedByPolicy("Blocked private IP")
            },
        )
        assertTrue("Expected BlockedByPolicy, got $blockedResult", blockedResult is GeoUpdateResult.BlockedByPolicy)
        assertEquals(listOf<Int?>(null), blockedCalls)
        assertFalse(File(runDir, "geoip.dat").exists())

        // 2. Unsafe mirror -> BlockedByPolicy before fetcher is ever invoked
        var mirrorFetcherCalled = false
        val badMirrorResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP_DAT,
            runDir = runDir,
            mirror = "http://127.0.0.1:8080/",
            proxyPort = 7895,
            fetcher = { _, destFile, _ ->
                mirrorFetcherCalled = true
                destFile.writeBytes(validPayload)
                SafeFileFetchResult.Ok(validPayload.size.toLong())
            },
        )
        assertTrue("Expected BlockedByPolicy for unsafe mirror, got $badMirrorResult", badMirrorResult is GeoUpdateResult.BlockedByPolicy)
        assertFalse("Fetcher must not be called for blocked mirror", mirrorFetcherCalled)

        // 3. NetworkError with proxyPort != null -> falls back to proxy and succeeds
        val fallbackCalls = mutableListOf<Int?>()
        val fallbackResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOSITE_DAT,
            runDir = runDir,
            proxyPort = 7895,
            fetcher = { _, destFile, proxyPort ->
                fallbackCalls.add(proxyPort)
                if (proxyPort == null) {
                    SafeFileFetchResult.NetworkError("Connection timed out")
                } else {
                    destFile.writeBytes(validPayload)
                    SafeFileFetchResult.Ok(validPayload.size.toLong())
                }
            },
        )
        assertTrue("Expected Success via proxy fallback, got $fallbackResult", fallbackResult is GeoUpdateResult.Success)
        val success = fallbackResult as GeoUpdateResult.Success
        assertTrue(success.usedProxyFallback)
        assertEquals(validPayload.size.toLong(), success.bytesWritten)
        assertEquals(listOf<Int?>(null, 7895), fallbackCalls)
        assertArrayEquals(validPayload, File(runDir, "geosite.dat").readBytes())

        // 4. NetworkError with proxyPort == null -> returns Error without second call
        val noProxyCalls = mutableListOf<Int?>()
        val noProxyResult = GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP_DAT,
            runDir = runDir,
            proxyPort = null,
            fetcher = { _, _, proxyPort ->
                noProxyCalls.add(proxyPort)
                SafeFileFetchResult.NetworkError("DNS failure")
            },
        )
        assertTrue("Expected Error when proxyPort is null, got $noProxyResult", noProxyResult is GeoUpdateResult.Error)
        assertEquals(listOf<Int?>(null), noProxyCalls)
        assertEquals(0, runDir.listFiles { _, name -> name.endsWith(".tmp") }.orEmpty().size)
    }

    @Test(expected = CancellationException::class)
    fun cancellationExceptionIsNeverSwallowed(): Unit = runBlocking {
        val runDir = tempFolder.newFolder("run-cancel")
        GeoDatabaseUpdater.updateWithFetcher(
            kind = GeoDatabaseKind.GEOIP,
            runDir = runDir,
            proxyPort = 7895,
            fetcher = { _, _, _ -> throw CancellationException("cancelled by caller") },
        )
        Unit
    }

    @Test
    fun inspectGeoFileSizesReportsExistingAndMissingDatabases() {
        val runDir = tempFolder.newFolder("run-inspect")

        // Empty directory reports 0L for all 3 databases
        val initial = GeoDatabaseUpdater.inspectGeoFileSizes(runDir)
        assertEquals(3, initial.size)
        assertEquals(0L, initial[GeoDatabaseKind.GEOIP])
        assertEquals(0L, initial[GeoDatabaseKind.GEOIP_DAT])
        assertEquals(0L, initial[GeoDatabaseKind.GEOSITE_DAT])

        // Populate Country.mmdb and geosite.dat; leave geoip.dat missing
        File(runDir, "Country.mmdb").writeBytes(ByteArray(32_768))
        File(runDir, "geosite.dat").writeBytes(ByteArray(65_536))

        val populated = GeoDatabaseUpdater.inspectGeoFileSizes(runDir)
        assertEquals(32_768L, populated[GeoDatabaseKind.GEOIP])
        assertEquals(0L, populated[GeoDatabaseKind.GEOIP_DAT])
        assertEquals(65_536L, populated[GeoDatabaseKind.GEOSITE_DAT])

        // If only lowercase country.mmdb exists, GEOIP falls back to reporting its size
        File(runDir, "Country.mmdb").delete()
        File(runDir, "country.mmdb").writeBytes(ByteArray(24_576))
        val fallbackMmdb = GeoDatabaseUpdater.inspectGeoFileSizes(runDir)
        assertEquals(24_576L, fallbackMmdb[GeoDatabaseKind.GEOIP])
    }
}
