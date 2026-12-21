package com.qzyrium.vpn

import com.qzyrium.vpn.vpn.ControllerReadyResult
import com.qzyrium.vpn.vpn.DirectTunReadyResult
import com.qzyrium.vpn.vpn.awaitControllerReady
import com.qzyrium.vpn.vpn.awaitDirectTunActive
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.suspendCancellableCoroutine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

class ControllerReadinessTest {

    @Test
    fun immediateSuccessMakesSingleProbeCall() = runBlocking {
        val calls = AtomicInteger(0)
        val result = awaitControllerReady(
            pollIntervalMs = 10L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { true },
            onProbeAttempt = { calls.incrementAndGet() },
            probeVersion = { "v1.19.0" },
        )
        assertEquals(ControllerReadyResult.READY, result)
        assertEquals(1, calls.get())
    }

    @Test
    fun twoFailuresThenSuccessMakesThreeProbeCalls() = runBlocking {
        val calls = AtomicInteger(0)
        val result = awaitControllerReady(
            pollIntervalMs = 5L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { true },
            onProbeAttempt = { calls.incrementAndGet() },
            probeVersion = {
                if (calls.get() < 3) null else "v1.19.0"
            },
        )
        assertEquals(ControllerReadyResult.READY, result)
        assertEquals(3, calls.get())
    }

    @Test
    fun stopsImmediatelyWhenProcessExits() = runBlocking {
        val calls = AtomicInteger(0)
        val running = AtomicBoolean(true)
        val result = awaitControllerReady(
            maxAttempts = 32,
            pollIntervalMs = 5L,
            totalTimeoutMs = 2_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { running.get() },
            onProbeAttempt = { calls.incrementAndGet() },
            probeVersion = {
                running.set(false)
                null
            },
        )
        assertEquals(ControllerReadyResult.PROCESS_EXITED, result)
        assertEquals(1, calls.get())
    }

    @Test
    fun hungProbeTimesOutWithinOverallDeadlineAndCancelsCall() = runBlocking {
        val probeCancelled = AtomicBoolean(false)
        val calls = AtomicInteger(0)
        val startMs = System.nanoTime() / 1_000_000L
        val result = awaitControllerReady(
            maxAttempts = 32,
            pollIntervalMs = 10L,
            totalTimeoutMs = 200L,
            perAttemptTimeoutMs = 100L,
            isCancelled = { false },
            isProcessRunning = { true },
            onProbeAttempt = { calls.incrementAndGet() },
            probeVersion = {
                suspendCancellableCoroutine { cont ->
                    cont.invokeOnCancellation { probeCancelled.set(true) }
                }
            },
        )
        val elapsedMs = (System.nanoTime() / 1_000_000L) - startMs
        assertEquals(ControllerReadyResult.TIMED_OUT, result)
        assertTrue("Expected hung probe to be cancelled", probeCancelled.get())
        assertTrue("Expected timeout near 200ms, got ${elapsedMs}ms", elapsedMs < 1_000L)
        assertTrue("Expected bounded probe count, got ${calls.get()}", calls.get() in 1..4)
    }

    @Test
    fun cancelledFlagStopsSubsequentProbes() = runBlocking {
        val calls = AtomicInteger(0)
        val cancelled = AtomicBoolean(false)
        val result = awaitControllerReady(
            maxAttempts = 32,
            pollIntervalMs = 5L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { cancelled.get() },
            isProcessRunning = { true },
            onProbeAttempt = { calls.incrementAndGet() },
            probeVersion = {
                cancelled.set(true)
                throw CancellationException("caller cancelled")
            },
        )
        assertEquals(ControllerReadyResult.CANCELLED, result)
        assertEquals(1, calls.get())
    }

    @Test
    fun directTunWaitsForDelayedActivation() = runBlocking {
        val calls = AtomicInteger(0)
        val result = awaitDirectTunActive(
            pollIntervalMs = 5L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { true },
            hasTunStartError = { false },
            probeTunEnabled = {
                calls.incrementAndGet() >= 3
            },
        )
        assertEquals(DirectTunReadyResult.ACTIVE, result)
        assertEquals(3, calls.get())
    }

    @Test
    fun directTunFailsFastOnStartErrorAndProcessExit() = runBlocking {
        val calls = AtomicInteger(0)
        val hasErr = AtomicBoolean(false)
        val errResult = awaitDirectTunActive(
            pollIntervalMs = 5L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { true },
            hasTunStartError = { hasErr.get() },
            probeTunEnabled = {
                calls.incrementAndGet()
                hasErr.set(true)
                false
            },
        )
        assertEquals(DirectTunReadyResult.START_ERROR, errResult)
        assertEquals(1, calls.get())

        val exitCalls = AtomicInteger(0)
        val running = AtomicBoolean(true)
        val exitResult = awaitDirectTunActive(
            pollIntervalMs = 5L,
            totalTimeoutMs = 1_000L,
            perAttemptTimeoutMs = 200L,
            isCancelled = { false },
            isProcessRunning = { running.get() },
            hasTunStartError = { false },
            probeTunEnabled = {
                exitCalls.incrementAndGet()
                running.set(false)
                null
            },
        )
        assertEquals(DirectTunReadyResult.PROCESS_EXITED, exitResult)
        assertEquals(1, exitCalls.get())
    }

    @Test
    fun directTunTimesOutWhenNeverEnabled() = runBlocking {
        val startMs = System.nanoTime() / 1_000_000L
        val result = awaitDirectTunActive(
            pollIntervalMs = 10L,
            totalTimeoutMs = 150L,
            perAttemptTimeoutMs = 100L,
            isCancelled = { false },
            isProcessRunning = { true },
            hasTunStartError = { false },
            probeTunEnabled = { false },
        )
        val elapsedMs = (System.nanoTime() / 1_000_000L) - startMs
        assertEquals(DirectTunReadyResult.TIMED_OUT, result)
        assertTrue("Expected timeout near 150ms, got ${elapsedMs}ms", elapsedMs < 1_000L)
    }
}
