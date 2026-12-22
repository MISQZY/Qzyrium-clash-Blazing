package com.qzyrium.vpn

import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.ui.BoundedProxyDelayRunner
import com.qzyrium.vpn.ui.ProxyDelayTestPlanner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

class ProxyDelayTestRunnerTest {

    private fun updateMax(max: AtomicInteger, candidate: Int) {
        while (true) {
            val prev = max.get()
            if (candidate <= prev || max.compareAndSet(prev, candidate)) return
        }
    }

    @Test
    fun overlappingThreeGroupsOf100NodesDeduplicateTo100AndBoundConcurrency() = runBlocking {
        val sharedNodes = (1..100).map { "node-$it" }
        val groups = listOf(
            ProxyGroup(name = "G1", type = "Selector", all = sharedNodes),
            ProxyGroup(name = "G2", type = "URLTest", all = sharedNodes),
            ProxyGroup(name = "G3", type = "Fallback", all = sharedNodes),
        )
        val byName = groups.associateBy { it.name }
        val (probes, reqs) = ProxyDelayTestPlanner.planForGroups(
            targetGroups = groups,
            allGroupsByName = byName,
            defaultTestUrl = "https://www.gstatic.com/generate_204",
            timeoutMs = 5000,
        )

        assertEquals(100, probes.size)
        assertEquals(3, reqs.size)

        val runner = BoundedProxyDelayRunner(maxConcurrency = 6, coalesceMs = 20L)
        val totalCalls = AtomicInteger(0)
        val activeCalls = AtomicInteger(0)
        val peakCalls = AtomicInteger(0)
        val finished = mutableSetOf<String>()

        runner.runProbes(
            uniqueProbes = probes,
            groupRequirements = reqs,
            isStillConnected = { true },
            probe = {
                totalCalls.incrementAndGet()
                val cur = activeCalls.incrementAndGet()
                updateMax(peakCalls, cur)
                try {
                    delay(5L)
                    42
                } finally {
                    activeCalls.decrementAndGet()
                }
            },
            onBatch = { _, finishedGroups ->
                synchronized(finished) { finished.addAll(finishedGroups) }
            },
        )

        assertEquals(100, totalCalls.get())
        assertTrue("Expected peak concurrency <= 6, got ${peakCalls.get()}", peakCalls.get() <= 6)
        assertEquals(setOf("G1", "G2", "G3"), finished)
    }

    @Test
    fun distinctGroupUrlsAndExpectedStatusAreNotMerged() = runBlocking {
        val nodes = (1..10).map { "node-$it" }
        val g1 = ProxyGroup(name = "Default", type = "Selector", all = nodes)
        val g2 = ProxyGroup(
            name = "Custom",
            type = "URLTest",
            all = nodes,
            testUrl = "https://cp.cloudflare.com/generate_204",
            expectedStatus = "204",
        )
        val groups = listOf(g1, g2)
        val (probes, _) = ProxyDelayTestPlanner.planForGroups(
            targetGroups = groups,
            allGroupsByName = groups.associateBy { it.name },
            defaultTestUrl = "https://www.gstatic.com/generate_204",
            timeoutMs = 5000,
        )
        assertEquals(20, probes.size)
    }

    @Test
    fun builtinTargetsAreSkipped() {
        val group = ProxyGroup(
            name = "Main",
            type = "Selector",
            all = listOf("DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE"),
        )
        val (probes, reqs) = ProxyDelayTestPlanner.planForGroups(
            targetGroups = listOf(group),
            allGroupsByName = mapOf("Main" to group),
            defaultTestUrl = "https://www.gstatic.com/generate_204",
            timeoutMs = 5000,
        )
        assertTrue(probes.isEmpty())
        assertEquals(emptySet<Any>(), reqs["Main"])
    }

    @Test
    fun cancellingMidTestCancelsInFlightProbesAndStopsRemaining() = runBlocking {
        val nodes = (1..30).map { "node-$it" }
        val group = ProxyGroup(name = "G1", type = "Selector", all = nodes)
        val (probes, reqs) = ProxyDelayTestPlanner.planForGroups(
            targetGroups = listOf(group),
            allGroupsByName = mapOf("G1" to group),
            defaultTestUrl = "https://www.gstatic.com/generate_204",
            timeoutMs = 5000,
        )
        val runner = BoundedProxyDelayRunner(maxConcurrency = 4, coalesceMs = 20L)
        val started = AtomicInteger(0)
        val cancelled = AtomicBoolean(false)

        val job = launch {
            try {
                runner.runProbes(
                    uniqueProbes = probes,
                    groupRequirements = reqs,
                    isStillConnected = { true },
                    probe = {
                        started.incrementAndGet()
                        suspendCancellableCoroutine<Int?> { cont ->
                            cont.invokeOnCancellation { cancelled.set(true) }
                        }
                    },
                    onBatch = { _, _ -> },
                )
            } catch (_: CancellationException) {
                // Expected on cancellation
            }
        }

        delay(50L)
        assertTrue("Expected at least one probe started", started.get() in 1..4)
        job.cancel()
        job.join()

        assertTrue("Expected in-flight probe cancellation", cancelled.get())
        assertTrue("Expected remaining probes not started, got ${started.get()}", started.get() <= 4)
    }

    @Test
    fun nestedProxyGroupsProbeBothSubGroupsAndLeafNodes() {
        val vpn = ProxyGroup(name = "VPN", type = "Selector", all = listOf("Auto", "Germany", "DIRECT"))
        val auto = ProxyGroup(name = "Auto", type = "URLTest", all = listOf("EU-1", "EU-2"))
        val germany = ProxyGroup(name = "Germany", type = "Fallback", all = listOf("EU-2", "REJECT"))
        val byName = listOf(vpn, auto, germany).associateBy { it.name }

        val (probes, reqs) = ProxyDelayTestPlanner.planForGroups(
            targetGroups = listOf(vpn),
            allGroupsByName = byName,
            defaultTestUrl = "https://www.gstatic.com/generate_204",
            timeoutMs = 5000,
        )

        val names = probes.map { it.nodeName }.toSet()
        assertEquals(setOf("Auto", "Germany", "EU-1", "EU-2"), names)
        assertEquals(setOf("Auto", "Germany", "EU-1", "EU-2"), reqs["VPN"]?.map { it.nodeName }?.toSet())
    }
}
