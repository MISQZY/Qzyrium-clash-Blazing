package com.qzyrium.vpn.ui

import com.qzyrium.vpn.data.ProxyGroup
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import java.util.concurrent.ConcurrentHashMap

internal data class DelayProbeKey(
    val nodeName: String,
    val testUrl: String,
    val timeoutMs: Int,
    val expectedStatus: String?,
)

internal object ProxyDelayTestPlanner {
    private val BUILTIN_TARGETS = setOf(
        "DIRECT",
        "REJECT",
        "REJECT-DROP",
        "PASS",
        "COMPATIBLE",
    )

    fun planForGroups(
        targetGroups: List<ProxyGroup>,
        allGroupsByName: Map<String, ProxyGroup>,
        defaultTestUrl: String,
        timeoutMs: Int,
    ): Pair<List<DelayProbeKey>, Map<String, Set<DelayProbeKey>>> {
        val uniqueOrdered = LinkedHashSet<DelayProbeKey>()
        val requirementsByGroup = LinkedHashMap<String, Set<DelayProbeKey>>()

        for (group in targetGroups) {
            val groupReqs = LinkedHashSet<DelayProbeKey>()
            val visitedGroups = HashSet<String>()
            collectGroupProbes(
                group = group,
                allGroupsByName = allGroupsByName,
                inheritedUrl = defaultTestUrl,
                inheritedExpected = null,
                timeoutMs = timeoutMs,
                visitedGroups = visitedGroups,
                out = groupReqs,
            )
            requirementsByGroup[group.name] = groupReqs
            uniqueOrdered.addAll(groupReqs)
        }
        return uniqueOrdered.toList() to requirementsByGroup
    }

    private fun collectGroupProbes(
        group: ProxyGroup,
        allGroupsByName: Map<String, ProxyGroup>,
        inheritedUrl: String,
        inheritedExpected: String?,
        timeoutMs: Int,
        visitedGroups: MutableSet<String>,
        out: MutableSet<DelayProbeKey>,
    ) {
        if (!visitedGroups.add(group.name)) return
        val effectiveUrl = group.testUrl?.trim()?.takeIf { it.isNotEmpty() } ?: inheritedUrl
        val effectiveExpected = group.expectedStatus?.trim()?.takeIf { it.isNotEmpty() } ?: inheritedExpected

        for (member in group.all) {
            if (member.uppercase() in BUILTIN_TARGETS) continue
            val nested = allGroupsByName[member]
            if (nested != null) {
                collectGroupProbes(
                    group = nested,
                    allGroupsByName = allGroupsByName,
                    inheritedUrl = effectiveUrl,
                    inheritedExpected = effectiveExpected,
                    timeoutMs = timeoutMs,
                    visitedGroups = visitedGroups,
                    out = out,
                )
            } else {
                out.add(
                    DelayProbeKey(
                        nodeName = member,
                        testUrl = effectiveUrl,
                        timeoutMs = timeoutMs,
                        expectedStatus = effectiveExpected,
                    ),
                )
            }
        }
    }
}

/**
 * Executes manual proxy delay probes with a global concurrency ceiling and in-flight
 * deduplication across overlapping groups while preserving per-group test URL/expected status.
 */
internal class BoundedProxyDelayRunner(
    maxConcurrency: Int = 6,
    private val coalesceMs: Long = 150L,
) {
    private val gate = Semaphore(maxConcurrency.coerceIn(1, 32))
    private val inFlight = ConcurrentHashMap<DelayProbeKey, Deferred<Int>>()

    suspend fun runProbes(
        uniqueProbes: List<DelayProbeKey>,
        groupRequirements: Map<String, Set<DelayProbeKey>>,
        isStillConnected: () -> Boolean,
        probe: suspend (DelayProbeKey) -> Int?,
        onBatch: (results: Map<String, Int>, finishedGroups: Set<String>) -> Unit,
    ) = coroutineScope {
        if (uniqueProbes.isEmpty()) {
            if (groupRequirements.isNotEmpty() && isStillConnected()) {
                onBatch(emptyMap(), groupRequirements.keys)
            }
            return@coroutineScope
        }

        val stateMutex = Mutex()
        val pendingResults = LinkedHashMap<String, Int>()
        val pendingFinished = LinkedHashSet<String>()
        val remainingByGroup = LinkedHashMap<String, MutableSet<DelayProbeKey>>()
        val groupsByProbe = LinkedHashMap<DelayProbeKey, MutableList<String>>()
        val alreadyFinished = HashSet<String>()

        for ((groupName, reqs) in groupRequirements) {
            if (reqs.isEmpty()) {
                alreadyFinished.add(groupName)
            } else {
                remainingByGroup[groupName] = reqs.toMutableSet()
                for (key in reqs) {
                    groupsByProbe.getOrPut(key) { mutableListOf() }.add(groupName)
                }
            }
        }
        if (alreadyFinished.isNotEmpty() && isStillConnected()) {
            onBatch(emptyMap(), alreadyFinished)
        }

        var flushScheduled = false
        var flushJob: Job? = null

        suspend fun flushPending(fromScheduledFlush: Boolean = false) {
            val resultsSnapshot: Map<String, Int>
            val finishedSnapshot: Set<String>
            stateMutex.withLock {
                if (fromScheduledFlush) flushScheduled = false
                if (pendingResults.isEmpty() && pendingFinished.isEmpty()) return
                resultsSnapshot = HashMap(pendingResults)
                finishedSnapshot = HashSet(pendingFinished)
                pendingResults.clear()
                pendingFinished.clear()
            }
            if (isStillConnected()) {
                onBatch(resultsSnapshot, finishedSnapshot)
            }
        }

        try {
            uniqueProbes.map { key ->
                async {
                    if (!isStillConnected()) return@async
                    val delayValue = runDeduplicated(key, probe)
                    if (!isStillConnected()) return@async

                    var shouldFlushNow = false
                    stateMutex.withLock {
                        pendingResults[key.nodeName] = delayValue
                        val waitingGroups = groupsByProbe[key].orEmpty()
                        for (gName in waitingGroups) {
                            val rem = remainingByGroup[gName] ?: continue
                            rem.remove(key)
                            if (rem.isEmpty()) {
                                remainingByGroup.remove(gName)
                                pendingFinished.add(gName)
                                shouldFlushNow = true
                            }
                        }
                        if (!shouldFlushNow && !flushScheduled) {
                            flushScheduled = true
                            flushJob = this@coroutineScope.launch {
                                delay(coalesceMs)
                                flushPending(fromScheduledFlush = true)
                            }
                        }
                    }
                    if (shouldFlushNow) {
                        flushJob?.cancel()
                        flushJob = null
                        flushPending(fromScheduledFlush = true)
                    }
                }
            }.awaitAll()
            flushJob?.cancel()
            flushPending()
        } catch (e: CancellationException) {
            flushJob?.cancel()
            throw e
        }
    }

    private suspend fun runDeduplicated(
        key: DelayProbeKey,
        probe: suspend (DelayProbeKey) -> Int?,
    ): Int = coroutineScope {
        val existing = inFlight[key]
        if (existing != null && existing.isActive) {
            return@coroutineScope try {
                existing.await()
            } catch (e: CancellationException) {
                throw e
            }
        }
        val created = async {
            gate.withPermit {
                probe(key) ?: 0
            }
        }
        val racer = inFlight.putIfAbsent(key, created)
        if (racer != null && racer.isActive) {
            created.cancel()
            return@coroutineScope racer.await()
        }
        try {
            created.await()
        } finally {
            inFlight.remove(key, created)
        }
    }
}
