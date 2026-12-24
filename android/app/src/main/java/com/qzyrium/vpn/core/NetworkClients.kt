package com.qzyrium.vpn.core

import okhttp3.OkHttpClient
import java.net.InetSocketAddress
import java.net.Proxy
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/**
 * Shared OkHttpClient base, proxy/pool helpers, and per-session Mihomo External Controller token.
 * Deriving scoped clients via `sharedHttpClient.newBuilder()` reuses the same
 * dispatcher thread pool and connection pool across the entire application.
 */
object NetworkClients {
    val sharedHttpClient: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

    val sessionControllerSecret: String = generateRandomHexToken(24)

    fun generateRandomHexToken(byteCount: Int): String {
        val bytes = ByteArray(byteCount)
        SecureRandom().nextBytes(bytes)
        return bytes.joinToString("") { "%02x".format(it) }
    }

    fun withLocalProxy(base: OkHttpClient = sharedHttpClient, proxyPort: Int): OkHttpClient {
        return base.newBuilder()
            .proxy(Proxy(Proxy.Type.HTTP, InetSocketAddress("127.0.0.1", proxyPort)))
            .build()
    }

    fun evictSharedPool() {
        runCatching { sharedHttpClient.connectionPool.evictAll() }
    }
}
