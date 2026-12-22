package com.qzyrium.vpn.vpn

import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.FileIoUtils
import hev.htproxy.TProxyService
import java.io.File

/**
 * High-level controller bridging Android `VpnService` `tunFd` packets into
 * Mihomo's local SOCKS5/HTTP `mixed-port` via `hev-socks5-tunnel` without root.
 */
object HevTunBridge {
    private val lock = Any()

    @Volatile
    var isRunning: Boolean = false
        private set

    fun isLibraryAvailable(): Boolean = runCatching { TProxyService.isAvailable }.getOrDefault(false)

    fun start(
        runDir: File,
        tunFd: Int,
        socksPort: Int,
        mtu: Int = AppConstants.TUN_MTU,
        enableIpv6: Boolean = false,
    ): Boolean = synchronized(lock) {
        if (!isLibraryAvailable()) return false
        stopLocked()

        // TUN interface owns 198.18.0.1 and DNS listens on 198.18.0.2;
        // mapdns fake-IP pool uses the disjoint 198.19.0.0/16 half of 198.18.0.0/15
        // so fake IPs can never collide with TUN or DNS addresses.
        val cfg = buildString {
            appendLine("misc:")
            // 24 KiB coroutine stack cuts per-socket native RAM by ~70% vs default 80 KiB
            appendLine("  task-stack-size: 24576")
            // 32 KiB TCP buffer halves per-socket lwIP RAM vs default 64 KiB over loopback.
            appendLine("  tcp-buffer-size: 32768")
            appendLine("  connect-timeout: 5000")
            // Separate TCP vs UDP idle timeouts:
            // - TCP 5 min keeps persistent push/messaging sockets (FCM, Telegram) alive without reconnect storms.
            // - UDP 30s reaps ephemeral 1-packet DNS/STUN/QUIC/NTP relays 10x faster to cut RAM & GC wakeups.
            appendLine("  tcp-read-write-timeout: 300000")
            appendLine("  udp-read-write-timeout: 30000")
            appendLine("  udp-copy-buffer-nums: 6")
            appendLine("  log-level: error")
            appendLine("tunnel:")
            appendLine("  name: tun0")
            appendLine("  mtu: $mtu")
            appendLine("  multi-queue: false")
            appendLine("  ipv4: ${AppConstants.TUN_IPV4_ADDRESS}")
            if (enableIpv6) {
                appendLine("  ipv6: '${AppConstants.TUN_IPV6_ADDRESS}'")
            }
            appendLine("socks5:")
            appendLine("  port: $socksPort")
            appendLine("  address: 127.0.0.1")
            appendLine("  udp: 'udp'")
            appendLine("mapdns:")
            appendLine("  address: ${AppConstants.TUN_IPV4_DNS}")
            appendLine("  port: 53")
            appendLine("  network: 198.19.0.0")
            appendLine("  netmask: 255.255.0.0")
            appendLine("  cache-size: 4096")
        }

        return runCatching {
            runDir.mkdirs()
            val configFile = File(runDir, "hev-tun.yaml")
            FileIoUtils.writeTextAtomic(configFile, cfg, allowCopyFallback = true)
            val started = TProxyService.TProxyStartService(configFile.absolutePath, tunFd)
            isRunning = started
            started
        }.getOrDefault(false)
    }

    fun stop() = synchronized(lock) {
        stopLocked()
    }

    private fun stopLocked() {
        val nativeRunning = isLibraryAvailable() && runCatching { TProxyService.TProxyIsRunning() }.getOrDefault(false)
        if (!isRunning && !nativeRunning) return
        isRunning = false
        if (isLibraryAvailable()) {
            runCatching { TProxyService.TProxyStopService() }
        }
    }
}
