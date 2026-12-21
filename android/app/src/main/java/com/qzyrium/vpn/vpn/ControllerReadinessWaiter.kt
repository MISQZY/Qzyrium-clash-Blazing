package com.qzyrium.vpn.vpn

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.coroutines.coroutineContext

internal enum class ControllerReadyResult {
    READY,
    PROCESS_EXITED,
    TIMED_OUT,
    CANCELLED,
}

/**
 * Waits for Mihomo's external controller to respond to `/version`, exiting immediately on the
 * first success, process death, cancellation, or overall deadline expiry.
 */
internal suspend fun awaitControllerReady(
    maxAttempts: Int = 32,
    pollIntervalMs: Long = 250L,
    totalTimeoutMs: Long = 8_000L,
    perAttemptTimeoutMs: Long = 2_000L,
    clockMs: () -> Long = { System.nanoTime() / 1_000_000L },
    isCancelled: () -> Boolean,
    isProcessRunning: () -> Boolean,
    onProbeAttempt: () -> Unit = {},
    probeVersion: suspend () -> String?,
): ControllerReadyResult {
    val startMs = clockMs()
    for (attempt in 0 until maxAttempts) {
        if (isCancelled()) return ControllerReadyResult.CANCELLED
        coroutineContext.ensureActive()
        if (!isProcessRunning()) return ControllerReadyResult.PROCESS_EXITED

        val remainingMs = totalTimeoutMs - (clockMs() - startMs)
        if (remainingMs <= 0L) break

        onProbeAttempt()
        val version = try {
            withTimeoutOrNull(minOf(perAttemptTimeoutMs, remainingMs)) {
                probeVersion()
            }
        } catch (e: CancellationException) {
            if (isCancelled()) return ControllerReadyResult.CANCELLED
            throw e
        }
        if (isCancelled()) return ControllerReadyResult.CANCELLED
        if (version != null) return ControllerReadyResult.READY
        if (!isProcessRunning()) return ControllerReadyResult.PROCESS_EXITED

        if (attempt < maxAttempts - 1) {
            val afterMs = totalTimeoutMs - (clockMs() - startMs)
            if (afterMs <= 0L) break
            delay(minOf(pollIntervalMs, afterMs))
        }
    }
    return when {
        isCancelled() -> ControllerReadyResult.CANCELLED
        !isProcessRunning() -> ControllerReadyResult.PROCESS_EXITED
        else -> ControllerReadyResult.TIMED_OUT
    }
}
