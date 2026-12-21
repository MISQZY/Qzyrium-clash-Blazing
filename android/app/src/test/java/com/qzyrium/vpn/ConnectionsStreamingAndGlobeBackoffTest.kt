package com.qzyrium.vpn

import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.ui.GlobePollPolicy
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.ByteArrayInputStream

class ConnectionsStreamingAndGlobeBackoffTest {

    private fun buildConnectionsPayload(count: Int): String = buildString {
        append("""{"downloadTotal":987654321,"uploadTotal":123456789,"connections":[""")
        for (i in 0 until count) {
            if (i > 0) append(',')
            append(
                """{"id":"c-$i","metadata":{"host":"host-$i.example.com","destinationIP":"1.2.3.4","destinationPort":"443","sourceIP":"198.18.0.1","sourcePort":"${10000 + i}","network":"tcp","type":"HTTPS","processPath":"com.app"},"rule":"MATCH","rulePayload":"","start":"2026-01-01T00:00:00Z","chains":["Node-${i % 5}","PROXY"],"download":${i * 10L},"upload":${i * 5L}}""",
            )
        }
        append("]}")
    }

    @Test
    fun streamParsersHandleThousandConnectionsWithoutDomAllocation() {
        val bytes = buildConnectionsPayload(1_000).toByteArray(Charsets.UTF_8)

        val totals = MihomoApiClient.parseTrafficTotalsStream(ByteArrayInputStream(bytes))
        assertEquals(987654321L to 123456789L, totals)

        val chains = MihomoApiClient.parseConnectionChainsStream(ByteArrayInputStream(bytes))
        assertEquals(1_000, chains.size)
        assertEquals(listOf("Node-0", "PROXY"), chains.first())
        assertEquals(listOf("Node-4", "PROXY"), chains.last())

        val (dl, ul, entries) = MihomoApiClient.parseConnectionsSnapshotStream(ByteArrayInputStream(bytes))
        assertEquals(987654321L, dl)
        assertEquals(123456789L, ul)
        assertEquals(1_000, entries.size)
        assertEquals("c-42", entries[42].id)
        assertEquals("host-42.example.com", entries[42].host)
        assertEquals("com.app", entries[42].process)
        assertEquals("MATCH", entries[42].rule)
        assertEquals(420L, entries[42].download)
        assertEquals(210L, entries[42].upload)
    }

    @Test
    fun streamParsersHandleNullConnectionsAndMissingMetadata() {
        val nullBytes = """{"downloadTotal":10,"uploadTotal":20,"connections":null}""".toByteArray(Charsets.UTF_8)
        assertEquals(10L to 20L, MihomoApiClient.parseTrafficTotalsStream(ByteArrayInputStream(nullBytes)))
        assertEquals(emptyList<List<String>>(), MihomoApiClient.parseConnectionChainsStream(ByteArrayInputStream(nullBytes)))
        assertEquals(Triple(10L, 20L, emptyList<Any>()), MihomoApiClient.parseConnectionsSnapshotStream(ByteArrayInputStream(nullBytes)))

        val sparseBytes = """{"downloadTotal":0,"uploadTotal":0,"connections":[{"id":"x","rule":"DOMAIN-SUFFIX","rulePayload":"example.com","chains":[]}]}""".toByteArray(Charsets.UTF_8)
        val (_, _, items) = MihomoApiClient.parseConnectionsSnapshotStream(ByteArrayInputStream(sparseBytes))
        assertEquals(1, items.size)
        assertEquals("DOMAIN-SUFFIX(example.com)", items[0].rule)
        assertEquals("tcp", items[0].network)
        assertEquals("", items[0].host)
    }

    @Test
    fun globePollPolicyBacksOffMonotonicallyToCap() {
        assertEquals(10_000L, GlobePollPolicy.nextIntervalMs(0))
        assertEquals(20_000L, GlobePollPolicy.nextIntervalMs(1))
        assertEquals(30_000L, GlobePollPolicy.nextIntervalMs(2))
        assertEquals(60_000L, GlobePollPolicy.nextIntervalMs(3))
        assertEquals(60_000L, GlobePollPolicy.nextIntervalMs(10))
    }
}
