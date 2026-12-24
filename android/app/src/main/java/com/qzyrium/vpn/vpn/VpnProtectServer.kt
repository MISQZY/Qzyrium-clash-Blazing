package com.qzyrium.vpn.vpn

import android.net.LocalServerSocket
import android.net.LocalSocket
import android.net.LocalSocketAddress
import android.os.ParcelFileDescriptor
import android.os.Process
import android.system.Os
import android.util.Log
import java.io.File
import java.io.FileDescriptor
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

/**
 * Same-UID Unix domain socket server receiving `SCM_RIGHTS` file descriptors from
 * `libmihomo.so`'s `dialer.DefaultSocketHook` and forwarding them to `VpnService.protect(fd)`.
 */
internal class VpnProtectServer(
    private val socketFile: File,
    private val protectFd: (Int) -> Boolean,
) {
    companion object {
        private const val TAG = "VpnProtectServer"
        private const val OP_PROTECT = 1
        private const val OP_HELLO = 2
        private const val STATUS_OK = 0
        private const val STATUS_ERR = 1
        private const val CLIENT_SO_TIMEOUT_MS = 2_000
        private const val WORKER_POOL_SIZE = 4
        private const val WORKER_QUEUE_CAPACITY = 256
        private const val WORKER_KEEP_ALIVE_SEC = 30L

        internal fun createWorkerPool(): java.util.concurrent.ThreadPoolExecutor =
            java.util.concurrent.ThreadPoolExecutor(
                WORKER_POOL_SIZE,
                WORKER_POOL_SIZE,
                WORKER_KEEP_ALIVE_SEC,
                java.util.concurrent.TimeUnit.SECONDS,
                java.util.concurrent.LinkedBlockingQueue(WORKER_QUEUE_CAPACITY),
            ) { runnable ->
                Thread(runnable, "vpn-protect-worker").apply { isDaemon = true }
            }.apply {
                allowCoreThreadTimeOut(true)
            }
    }

    val socketPath: String get() = socketFile.absolutePath
    val handshakeReceived = AtomicBoolean(false)
    val protectedCount = AtomicLong(0L)
    val failedCount = AtomicLong(0L)

    private val lock = Any()
    private val stopped = AtomicBoolean(false)

    // Keep strong references to BOTH LocalSocket and LocalServerSocket until stop()
    // so GC finalization cannot close the underlying listening FD while accepting.
    private var boundSocket: LocalSocket? = null
    private var serverSocket: LocalServerSocket? = null
    private var workerPool: ExecutorService? = null
    private var acceptThread: Thread? = null

    fun resetHandshake() {
        handshakeReceived.set(false)
    }

    fun isRunning(): Boolean = synchronized(lock) {
        !stopped.get() && serverSocket != null && acceptThread?.isAlive == true
    }

    fun start(): Result<Unit> = runCatching {
        synchronized(lock) {
            if (!stopped.get() && serverSocket != null && acceptThread?.isAlive == true) return@runCatching
            stopped.set(false)
            socketFile.parentFile?.mkdirs()
            runCatching { socketFile.delete() }

            val bound = LocalSocket(LocalSocket.SOCKET_STREAM)
            try {
                bound.bind(LocalSocketAddress(socketFile.absolutePath, LocalSocketAddress.Namespace.FILESYSTEM))
                val srv = LocalServerSocket(bound.fileDescriptor)
                val pool = createWorkerPool()
                boundSocket = bound
                serverSocket = srv
                workerPool = pool
                acceptThread = thread(isDaemon = true, name = "vpn-protect-accept") {
                    acceptLoop(srv, pool)
                }
            } catch (e: Throwable) {
                runCatching { bound.close() }
                runCatching { socketFile.delete() }
                throw e
            }
        }
    }

    private fun acceptLoop(srv: LocalServerSocket, pool: ExecutorService) {
        try {
            while (!stopped.get()) {
                val client = try {
                    srv.accept()
                } catch (e: Throwable) {
                    if (!stopped.get()) {
                        Log.w(TAG, "Accept failed: ${e.message}")
                    }
                    break
                }
                try {
                    pool.execute { handleClient(client) }
                } catch (_: Throwable) {
                    runCatching { client.close() }
                }
            }
        } finally {
            stopped.set(true)
            synchronized(lock) {
                if (serverSocket === srv) {
                    serverSocket = null
                }
            }
            runCatching { srv.close() }
        }
    }

    private fun handleClient(client: LocalSocket) {
        try {
            client.soTimeout = CLIENT_SO_TIMEOUT_MS
            val myUid = Process.myUid()
            val peerUid = runCatching { client.peerCredentials.uid }.getOrDefault(-1)
            if (peerUid != myUid) {
                writeStatus(client, STATUS_ERR)
                return
            }

            val input = client.inputStream
            val op = input.read()
            when (op) {
                OP_HELLO -> {
                    handshakeReceived.set(true)
                    writeStatus(client, STATUS_OK)
                }
                OP_PROTECT -> {
                    val fds: Array<FileDescriptor>? = runCatching { client.ancillaryFileDescriptors }.getOrNull()
                    try {
                        if (fds != null && fds.isNotEmpty()) {
                            val ok = runCatching {
                                ParcelFileDescriptor.dup(fds[0]).use { pfd ->
                                    protectFd(pfd.fd)
                                }
                            }.getOrDefault(false)
                            if (ok) {
                                protectedCount.incrementAndGet()
                                writeStatus(client, STATUS_OK)
                            } else {
                                failedCount.incrementAndGet()
                                writeStatus(client, STATUS_ERR)
                            }
                        } else {
                            failedCount.incrementAndGet()
                            writeStatus(client, STATUS_ERR)
                        }
                    } finally {
                        fds?.forEach { fd ->
                            runCatching { Os.close(fd) }
                        }
                    }
                }
                else -> {
                    writeStatus(client, STATUS_ERR)
                }
            }
        } catch (e: Throwable) {
            if (!stopped.get()) {
                Log.w(TAG, "Client handling error: ${e.message}")
            }
        } finally {
            runCatching { client.close() }
        }
    }

    private fun writeStatus(client: LocalSocket, status: Int) {
        runCatching {
            val out = client.outputStream
            out.write(status)
            out.flush()
        }
    }

    fun stop() {
        val srv: LocalServerSocket?
        val bound: LocalSocket?
        val pool: ExecutorService?
        synchronized(lock) {
            if (stopped.getAndSet(true) && serverSocket == null && boundSocket == null) return
            srv = serverSocket
            bound = boundSocket
            pool = workerPool
            serverSocket = null
            boundSocket = null
            workerPool = null
            acceptThread = null
        }
        runCatching { srv?.close() }
        runCatching { bound?.close() }
        runCatching { pool?.shutdownNow() }
        runCatching { socketFile.delete() }
    }
}
