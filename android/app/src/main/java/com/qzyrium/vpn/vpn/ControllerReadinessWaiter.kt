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

internal enum class DirectTunReadyResult {
    ACTIVE,
    START_ERROR,
    PROCESS_EXITED,
    TIMED_OUT,
    CANCELLED,
}

/**
 * Waits for Mihomo's Direct TUN listener to report `tun.enable == true` after the external
 * controller begins responding to `/version` (since `hub.ApplyConfig` starts the HTTP controller
 * before `executor.ApplyConfig` finishes loading rule-sets and calling `updateTun`).
 */
internal suspend fun awaitDirectTunActive(
    pollIntervalMs: Long = 100L,
    totalTimeoutMs: Long = 8_000L,
    perAttemptTimeoutMs: Long = 1_500L,
    clockMs: () -> Long = { System.nanoTime() / 1_000_000L },
    isCancelled: () -> Boolean,
    isProcessRunning: () -> Boolean,
    hasTunStartError: () -> Boolean,
    probeTunEnabled: suspend () -> Boolean?,
): DirectTunReadyResult {
    val startMs = clockMs()
    while (true) {
        if (isCancelled()) return DirectTunReadyResult.CANCELLED
        coroutineContext.ensureActive()
        if (hasTunStartError()) return DirectTunReadyResult.START_ERROR
        if (!isProcessRunning()) return DirectTunReadyResult.PROCESS_EXITED

        val remainingMs = totalTimeoutMs - (clockMs() - startMs)
        if (remainingMs <= 0L) break

        val enabled = try {
            withTimeoutOrNull(minOf(perAttemptTimeoutMs, remainingMs)) {
                probeTunEnabled()
            }
        } catch (e: CancellationException) {
            if (isCancelled()) return DirectTunReadyResult.CANCELLED
            throw e
        }
        if (isCancelled()) return DirectTunReadyResult.CANCELLED
        if (hasTunStartError()) return DirectTunReadyResult.START_ERROR
        if (enabled == true) return DirectTunReadyResult.ACTIVE
        if (!isProcessRunning()) return DirectTunReadyResult.PROCESS_EXITED

        val afterMs = totalTimeoutMs - (clockMs() - startMs)
        if (afterMs <= 0L) break
        delay(minOf(pollIntervalMs, afterMs))
    }
    return when {
        isCancelled() -> DirectTunReadyResult.CANCELLED
        hasTunStartError() -> DirectTunReadyResult.START_ERROR
        !isProcessRunning() -> DirectTunReadyResult.PROCESS_EXITED
        else -> DirectTunReadyResult.TIMED_OUT
    }
}
