package com.qzyrium.vpn.core

import okhttp3.OkHttpClient
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/**
 * Shared OkHttpClient base and per-session Mihomo External Controller token.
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

    val sessionControllerSecret: String = run {
        val bytes = ByteArray(24)
        SecureRandom().nextBytes(bytes)
        bytes.joinToString("") { "%02x".format(it) }
    }
}
