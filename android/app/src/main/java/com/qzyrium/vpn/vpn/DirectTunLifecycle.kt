package com.qzyrium.vpn.vpn

import com.qzyrium.vpn.data.TunStack

internal sealed interface DirectTunVerification {
    data object Active : DirectTunVerification
    data object Cancelled : DirectTunVerification
    data class Failed(val reason: String) : DirectTunVerification
}

/**
 * Determine the ordered Direct TUN stack candidates based on user preference and whether
 * `libmihomo.so` exposes the socket-protect hook required by non-gvisor stacks.
 */
internal fun resolveDirectTunCandidateStacks(
    preferred: TunStack,
    hasProtectHook: Boolean,
    onMissingProtectHook: () -> Unit,
): List<TunStack> =
    if (preferred != TunStack.GVISOR) {
        if (hasProtectHook) {
            listOf(preferred, TunStack.GVISOR)
        } else {
            onMissingProtectHook()
            listOf(TunStack.GVISOR)
        }
    } else {
        listOf(TunStack.GVISOR)
    }

/**
 * Shared verification step for Direct Mihomo TUN startup and post-exit recovery.
 * Confirms `tun.enable=true` via controller polling and verifies that the protect-socket
 * hook completed its handshake when a non-gvisor stack is active.
 */
internal suspend fun verifyDirectTunActivation(
    isCancelled: () -> Boolean,
    isProcessRunning: () -> Boolean,
    hasTunStartError: () -> Boolean,
    getTunStartError: () -> String?,
    probeTunEnabled: suspend () -> Boolean?,
    needProtect: Boolean,
    isProtectHandshakeReceived: () -> Boolean,
    phaseLabel: String,
): DirectTunVerification {
    val tunState = awaitDirectTunActive(
        isCancelled = isCancelled,
        isProcessRunning = isProcessRunning,
        hasTunStartError = hasTunStartError,
        probeTunEnabled = probeTunEnabled,
    )
    return when (tunState) {
        DirectTunReadyResult.CANCELLED -> DirectTunVerification.Cancelled
        DirectTunReadyResult.START_ERROR -> DirectTunVerification.Failed(
            getTunStartError() ?: "Start TUN listening error",
        )
        DirectTunReadyResult.PROCESS_EXITED -> DirectTunVerification.Failed(
            "VPN core exited while activating Direct TUN",
        )
        DirectTunReadyResult.TIMED_OUT -> DirectTunVerification.Failed(
            "Mihomo reported tun.enable=false after $phaseLabel",
        )
        DirectTunReadyResult.ACTIVE -> {
            if (needProtect && !isProtectHandshakeReceived()) {
                val suffix = if (phaseLabel == "startup") "" else " after $phaseLabel"
                DirectTunVerification.Failed("Direct TUN protect hook did not connect$suffix")
            } else {
                DirectTunVerification.Active
            }
        }
    }
}
