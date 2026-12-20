package com.qzyrium.vpn.core

import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.net.InetAddress
import java.net.UnknownHostException
import java.util.Base64

class SafeImageLoaderTest {

    @get:Rule
    val tempFolder = TemporaryFolder()

    private val dummyClient = OkHttpClient.Builder()
        .followRedirects(false)
        .followSslRedirects(false)
        .build()

    @Test
    fun blocksLocalhostAndTrailingDotsAndIp6Aliases() {
        val blocked = listOf(
            "",
            "   ",
            "localhost",
            "LOCALHOST",
            "localhost.",
            "localhost..",
            "sub.localhost",
            "sub.localhost.",
            "printer.local",
            "printer.local.",
            "my.printer.local..",
            "ip6-localhost",
            "ip6-localhost.",
            "ip6-loopback",
            "ip6-loopback.",
            "host.ip6-localhost",
        )
        for (host in blocked) {
            assertTrue("Expected blocked host: '$host'", SafeImageLoader.isBlockedHostSyntax(host))
        }
    }

    @Test
    fun blocksPrivateLoopbackCgnatLinkLocalIpv4Literals() {
        val blockedIps = listOf(
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "127.0.0.1.",
            "127.255.255.254",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.254",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.0.1",
            "192.168.1.254",
            "198.18.0.1",
            "198.18.0.2",
            "198.19.255.254",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
        )
        for (ip in blockedIps) {
            assertTrue("Expected blocked IPv4: $ip", SafeImageLoader.isBlockedHostSyntax(ip))
        }
    }

    @Test
    fun blocksNonCanonicalHexOctalIntegerIpv4Literals() {
        val nonCanonical = listOf(
            "0x7f000001",
            "0X7F000001",
            "0x7f.0.0.1",
            "0x7f.0x0.0x0.0x1",
            "0177.0.0.1",
            "0177.00.00.01",
            "017700000001",
            "2130706433",
            "167772161",
            "127.1",
            "127.0.1",
            "10.1",
            "192.168.1",
            "012.0.0.1",
            "300.1.1.1",
        )
        for (host in nonCanonical) {
            assertTrue(
                "Expected non-canonical IPv4 literal to be blocked: $host",
                SafeImageLoader.isBlockedHostSyntax(host),
            )
        }
    }

    @Test
    fun blocksIpv6LoopbackUlaLinkLocalAndIpv4Mapped() {
        val blockedIpv6 = listOf(
            "::1",
            "[::1]",
            "::",
            "[::]",
            "fc00::1",
            "[fd12:3456:789a::1]",
            "fe80::1",
            "[fe80::1%eth0]",
            "ff02::1",
            "::ffff:127.0.0.1",
            "[::ffff:127.0.0.1]",
            "::ffff:10.0.0.1",
            "::ffff:192.168.1.1",
            "::ffff:100.64.0.1",
            "::ffff:169.254.169.254",
            "::ffff:7f00:1",
            "64:ff9b::127.0.0.1",
            "[64:ff9b::127.0.0.1]",
            "64:ff9b::198.18.0.1",
            "64:ff9b::10.0.0.1",
            "64:ff9b::7f00:1",
        )
        for (ip in blockedIpv6) {
            assertTrue("Expected blocked IPv6: $ip", SafeImageLoader.isBlockedHostSyntax(ip))
        }
    }

    @Test
    fun allowsValidPublicHostsAndPublicIps() {
        val allowed = listOf(
            "example.com",
            "cdn.example.com.",
            "123.example.com",
            "0x12.example.org",
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.254",
            "100.128.0.1",
            "172.15.255.255",
            "172.32.0.1",
            "2606:4700:4700::1111",
            "[2606:4700:4700::1111]",
            "::ffff:8.8.8.8",
        )
        for (host in allowed) {
            assertFalse("Expected valid public host to be allowed: $host", SafeImageLoader.isBlockedHostSyntax(host))
        }
    }

    @Test
    fun base64DataImageDecodingRespectsBoundsAndPrefix() {
        val payload = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
        val b64 = Base64.getEncoder().encodeToString(payload)
        val dataUri = "data:image/png;base64,$b64"

        val decoded = SafeImageLoader.decodeBase64DataImage(dataUri, maxBytes = 64)
        assertNotNull(decoded)
        assertArrayEquals(payload, decoded)

        // Exceeding maxBytes is rejected
        assertNull(SafeImageLoader.decodeBase64DataImage(dataUri, maxBytes = payload.size - 1))
        // Non-image data URI is rejected
        assertNull(SafeImageLoader.decodeBase64DataImage("data:text/html;base64,$b64", maxBytes = 64))
        // Missing base64 marker is rejected
        assertNull(SafeImageLoader.decodeBase64DataImage("data:image/png,$b64", maxBytes = 64))
        // Oversized base64 string rejected before decode
        val huge = "data:image/png;base64," + "A".repeat(400)
        assertNull(SafeImageLoader.decodeBase64DataImage(huge, maxBytes = 100))
    }

    @Test
    fun fetchHttpsResultDistinguishesPolicyBlockFromNetworkError() = runBlocking {
        // 1. Plain HTTP -> BlockedByPolicy
        val httpRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "http://example.com/logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
        )
        assertTrue("Expected BlockedByPolicy for http://", httpRes is SafeFetchResult.BlockedByPolicy)

        // 2. Blocked host syntax (trailing dot localhost) -> BlockedByPolicy
        val localhostRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://localhost./logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
        )
        assertTrue("Expected BlockedByPolicy for localhost.", localhostRes is SafeFetchResult.BlockedByPolicy)

        // 3. Embedded credentials -> BlockedByPolicy
        val credsRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://user:pass@example.com/logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
        )
        assertTrue("Expected BlockedByPolicy for embedded credentials", credsRes is SafeFetchResult.BlockedByPolicy)
        assertFalse(SafeImageLoader.isValidHttpsExternalUrl("https://user:pass@example.com/logo.png"))

        // 4. Qzyrium TUN/mapdns range 198.18.0.0/15 -> BlockedByPolicy
        val tunRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://198.18.0.1/logo.png",
            maxBytes = 1024,
            checkDnsLocally = false,
        )
        assertTrue("Expected BlockedByPolicy for 198.18.0.1", tunRes is SafeFetchResult.BlockedByPolicy)

        // 5. NAT64 embedded loopback 64:ff9b::127.0.0.1 -> BlockedByPolicy
        val nat64Res = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://[64:ff9b::127.0.0.1]/logo.png",
            maxBytes = 1024,
            checkDnsLocally = false,
        )
        assertTrue("Expected BlockedByPolicy for NAT64 64:ff9b::127.0.0.1", nat64Res is SafeFetchResult.BlockedByPolicy)

        // 6. Hex IP literal -> BlockedByPolicy
        val hexRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://0x7f000001/logo.png",
            maxBytes = 1024,
            checkDnsLocally = false,
        )
        assertTrue("Expected BlockedByPolicy for hex IP", hexRes is SafeFetchResult.BlockedByPolicy)

        // 7. Public-looking hostname resolving to private/loopback IP (DNS rebinding / nip.io) -> BlockedByPolicy
        val dnsPrivateRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://127.0.0.1.nip.io/logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
            resolver = { arrayOf(InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))) },
        )
        assertTrue(
            "Expected BlockedByPolicy when DNS resolves to 127.0.0.1, got $dnsPrivateRes",
            dnsPrivateRes is SafeFetchResult.BlockedByPolicy,
        )

        // 8. Mixed public + private DNS answer -> BlockedByPolicy
        val dnsMixedRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://dual.example.com/logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
            resolver = {
                arrayOf(
                    InetAddress.getByAddress(byteArrayOf(1, 1, 1, 1)),
                    InetAddress.getByAddress(byteArrayOf(10, 0, 0, 5)),
                )
            },
        )
        assertTrue(
            "Expected BlockedByPolicy when any resolved IP is private",
            dnsMixedRes is SafeFetchResult.BlockedByPolicy,
        )

        // 9. Transient DNS failure (UnknownHostException) -> NetworkError (eligible for proxy fallback)
        val dnsOfflineRes = SafeImageLoader.fetchHttpsResult(
            client = dummyClient,
            initialUrl = "https://cdn.example.com/logo.png",
            maxBytes = 1024,
            checkDnsLocally = true,
            resolver = { throw UnknownHostException("Unable to resolve host") },
        )
        assertTrue(
            "Expected NetworkError on transient DNS failure, got $dnsOfflineRes",
            dnsOfflineRes is SafeFetchResult.NetworkError,
        )

        // 10. fetchHttpsToFile enforces the same SSRF/credential policy without creating destination file
        val destFile = tempFolder.newFolder("dl").resolve("out.dat")
        val filePolicyRes = SafeImageLoader.fetchHttpsToFile(
            client = dummyClient,
            initialUrl = "https://user:pass@example.com/file.dat",
            destFile = destFile,
            maxBytes = 1024L,
            checkDnsLocally = true,
        )
        assertTrue("Expected BlockedByPolicy from fetchHttpsToFile", filePolicyRes is SafeFileFetchResult.BlockedByPolicy)
        assertFalse(destFile.exists())
    }

    @Test
    fun isBlockedAddressCoversIpv4MappedAndNat64Ipv6() {
        val mappedPrivate = InetAddress.getByAddress(
            byteArrayOf(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1, -1, 100, 64, 1, 2),
        )
        val mappedPublic = InetAddress.getByAddress(
            byteArrayOf(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1, -1, 1, 1, 1, 1),
        )
        val nat64Loopback = InetAddress.getByAddress(
            byteArrayOf(0x00, 0x64, 0xFF.toByte(), 0x9B.toByte(), 0, 0, 0, 0, 0, 0, 0, 0, 127, 0, 0, 1),
        )
        val nat64Tun = InetAddress.getByAddress(
            byteArrayOf(0x00, 0x64, 0xFF.toByte(), 0x9B.toByte(), 0, 0, 0, 0, 0, 0, 0, 0, 198.toByte(), 18, 0, 1),
        )
        val nat64Public = InetAddress.getByAddress(
            byteArrayOf(0x00, 0x64, 0xFF.toByte(), 0x9B.toByte(), 0, 0, 0, 0, 0, 0, 0, 0, 8, 8, 8, 8),
        )
        assertTrue(SafeImageLoader.isBlockedAddress(mappedPrivate))
        assertFalse(SafeImageLoader.isBlockedAddress(mappedPublic))
        assertTrue(SafeImageLoader.isBlockedAddress(nat64Loopback))
        assertTrue(SafeImageLoader.isBlockedAddress(nat64Tun))
        assertFalse(SafeImageLoader.isBlockedAddress(nat64Public))
        assertEquals(32, SafeImageLoader.sha256CacheKey("https://example.com/a.png").length)
    }

    @Test
    fun isBlockedIpCoversIpv6TransitionAndNat64LocalRanges() {
        val blockedTransitionIps = listOf(
            "2002:7f00:0001::1", // 6to4
            "2002:0101:0101::1", // 6to4
            "2001:0000:4136:e378:8000:63bf:3fff:fdd2", // Teredo
            "::ffff:0:127.0.0.1", // IPv4-translated loopback
            "::ffff:0:10.0.0.1", // IPv4-translated RFC1918
            "64:ff9b:1::1", // NAT64 local
            "[64:ff9b:1::10.0.0.1]", // NAT64 local bracketed
            "fec0::1", // site-local
            "not-an-ip",
            "",
        )
        for (ip in blockedTransitionIps) {
            assertTrue("Expected blocked IP: $ip", SafeImageLoader.isBlockedIp(ip))
        }
        assertFalse(SafeImageLoader.isBlockedIp("1.1.1.1"))
        assertFalse(SafeImageLoader.isBlockedIp("2606:4700:4700::1111"))
        assertFalse(SafeImageLoader.isBlockedIp("[2606:4700:4700::1111]"))
    }
}
