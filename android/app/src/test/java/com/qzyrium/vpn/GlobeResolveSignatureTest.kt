package com.qzyrium.vpn

import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.ui.computeGlobeResolveSignature
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class GlobeResolveSignatureTest {
    @Test
    fun signatureChangesWhenPositiveDelaysAppearOrUpdateAndIsOrderIndependent() {
        val origin = GlobePoint(lat = 55.75f, lon = 37.61f, label = "Moscow", countryCode = "RU")
        val groups = listOf(ProxyGroup(name = "VPN", type = "Selector", now = "EU-2"))
        val chains = listOf(listOf("EU-2", "VPN"))

        val nodesNull = mapOf(
            "EU-2" to ProxyNodeInfo(name = "EU-2", delay = null),
            "EU-1" to ProxyNodeInfo(name = "EU-1", delay = null),
        )
        val nodesWith52 = mapOf(
            "EU-2" to ProxyNodeInfo(name = "EU-2", delay = 52),
            "EU-1" to ProxyNodeInfo(name = "EU-1", delay = null),
        )
        val nodesWith32 = mapOf(
            "EU-2" to ProxyNodeInfo(name = "EU-2", delay = 32),
            "EU-1" to ProxyNodeInfo(name = "EU-1", delay = null),
        )
        val nodesWithTwoOrderA = linkedMapOf(
            "EU-2" to ProxyNodeInfo(name = "EU-2", delay = 52),
            "EU-1" to ProxyNodeInfo(name = "EU-1", delay = 32),
        )
        val nodesWithTwoOrderB = linkedMapOf(
            "EU-1" to ProxyNodeInfo(name = "EU-1", delay = 32),
            "EU-2" to ProxyNodeInfo(name = "EU-2", delay = 52),
        )

        val sigNull = computeGlobeResolveSignature("p1", RoutingMode.RULE, origin, groups, nodesNull, chains)
        val sig52 = computeGlobeResolveSignature("p1", RoutingMode.RULE, origin, groups, nodesWith52, chains)
        val sig32 = computeGlobeResolveSignature("p1", RoutingMode.RULE, origin, groups, nodesWith32, chains)
        val sigA = computeGlobeResolveSignature("p1", RoutingMode.RULE, origin, groups, nodesWithTwoOrderA, chains)
        val sigB = computeGlobeResolveSignature("p1", RoutingMode.RULE, origin, groups, nodesWithTwoOrderB, chains)

        assertNotEquals(sigNull, sig52)
        assertNotEquals(sig52, sig32)
        assertEquals(sigA, sigB)
    }
}
