package com.qzyrium.vpn.ui

import com.qzyrium.vpn.data.ProxyGroup
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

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
                val nestedUrl = nested.testUrl?.trim()?.takeIf { it.isNotEmpty() } ?: effectiveUrl
                val nestedExpected = nested.expectedStatus?.trim()?.takeIf { it.isNotEmpty() } ?: effectiveExpected
                out.add(
                    DelayProbeKey(
                        nodeName = member,
                        testUrl = nestedUrl,
                        timeoutMs = timeoutMs,
                        expectedStatus = nestedExpected,
                    ),
                )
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
    private class InFlightProbe(
        val deferred: Deferred<Int>,
        val waiters: AtomicInteger = AtomicInteger(1),
        val waiterJobs: MutableSet<Job> = ConcurrentHashMap.newKeySet(),
    )

    private val gate = Semaphore(maxConcurrency.coerceIn(1, 32))
    private val sharedScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val inFlight = ConcurrentHashMap<DelayProbeKey, InFlightProbe>()

    fun close() {
        sharedScope.cancel()
    }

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

        val scopeJob = coroutineContext[Job]
        try {
            uniqueProbes.map { key ->
                async {
                    if (!isStillConnected()) return@async
                    val delayValue = runDeduplicated(key, scopeJob, probe)
                    if (!isStillConnected()) return@async

                    var shouldFlushNow = false
                    var jobToCancel: Job? = null
                    stateMutex.withLock {
                        val prev = pendingResults[key.nodeName]
                        if (prev == null || prev <= 0 || delayValue > 0) {
                            pendingResults[key.nodeName] = delayValue
                        }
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
                        if (shouldFlushNow) {
                            jobToCancel = flushJob
                            flushJob = null
                            flushScheduled = false
                        } else if (!flushScheduled) {
                            flushScheduled = true
                            flushJob = this@coroutineScope.launch {
                                delay(coalesceMs)
                                flushPending(fromScheduledFlush = true)
                            }
                        }
                    }
                    if (shouldFlushNow) {
                        jobToCancel?.cancel()
                        flushPending(fromScheduledFlush = true)
                    }
                }
            }.awaitAll()
            val remainingFlushJob = stateMutex.withLock {
                val j = flushJob
                flushJob = null
                flushScheduled = false
                j
            }
            remainingFlushJob?.cancel()
            flushPending()
        } catch (e: CancellationException) {
            val remainingFlushJob = stateMutex.withLock {
                val j = flushJob
                flushJob = null
                flushScheduled = false
                j
            }
            remainingFlushJob?.cancel()
            throw e
        }
    }

    private suspend fun runDeduplicated(
        key: DelayProbeKey,
        scopeJob: Job?,
        probe: suspend (DelayProbeKey) -> Int?,
    ): Int {
        var createdEntry: InFlightProbe? = null
        val entry = inFlight.compute(key) { _, existing ->
            if (existing != null && !existing.deferred.isCompleted && !existing.deferred.isCancelled) {
                scopeJob?.let { existing.waiterJobs.add(it) }
                existing.waiters.incrementAndGet()
                existing
            } else {
                lateinit var holder: InFlightProbe
                val deferred = sharedScope.async(start = CoroutineStart.LAZY) {
                    try {
                        gate.withPermit {
                            if (holder.waiters.get() <= 0 ||
                                (holder.waiterJobs.isNotEmpty() && holder.waiterJobs.none { it.isActive })
                            ) {
                                throw CancellationException("All delay probe waiters cancelled")
                            }
                            probe(key) ?: 0
                        }
                    } finally {
                        inFlight.remove(key, holder)
                    }
                }
                holder = InFlightProbe(deferred)
                scopeJob?.let { holder.waiterJobs.add(it) }
                createdEntry = holder
                holder
            }
        }!!
        val released = AtomicBoolean(false)
        fun releaseWaiter() {
            if (released.compareAndSet(false, true)) {
                scopeJob?.let { entry.waiterJobs.remove(it) }
                if (entry.waiters.decrementAndGet() <= 0) {
                    if (inFlight.remove(key, entry)) {
                        entry.deferred.cancel()
                    }
                }
            }
        }
        val cancelHandle = currentCoroutineContext()[Job]?.invokeOnCompletion { cause ->
            if (cause != null) {
                releaseWaiter()
            }
        }
        if (entry === createdEntry && !released.get()) {
            entry.deferred.start()
        }
        return try {
            entry.deferred.await()
        } finally {
            cancelHandle?.dispose()
            releaseWaiter()
        }
    }
}
