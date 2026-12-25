package com.qzyrium.vpn.vpn

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.VpnService
import android.os.Build
import android.os.DeadObjectException
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import androidx.core.content.ContextCompat
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.TunEngine
import com.qzyrium.vpn.data.TunStack
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnDiagnosticsSnapshot
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.data.VpnTrafficSnapshot
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.coroutineContext

/**
 * Android VpnService hosting the TUN interface, per-app Split Tunneling,
 * Mihomo core lifecycle, foreground notification, and live traffic/log StateFlows.
 */
class QzyriumVpnService : VpnService() {

    companion object {
        private const val TAG = "QzyriumVpnService"

        const val ACTION_START = "com.qzyrium.vpn.action.START"
        const val ACTION_STOP = "com.qzyrium.vpn.action.STOP"
        const val ACTION_RELOAD = "com.qzyrium.vpn.action.RELOAD"

        private val CRASH_RETRY_BACKOFF_MS = longArrayOf(1_000L, 3_000L, 8_000L)
        private const val HEALTHY_UPTIME_RESET_MS = 60_000L

        private val _snapshot = MutableStateFlow(VpnServiceSnapshot())
        val snapshot: StateFlow<VpnServiceSnapshot> = _snapshot.asStateFlow()

        private val _traffic = MutableStateFlow(VpnTrafficSnapshot())
        val traffic: StateFlow<VpnTrafficSnapshot> = _traffic.asStateFlow()

        private val logLock = Any()
        private val logRing = ArrayDeque<LogEntry>(AppConstants.MAX_LOG_RING_ENTRIES)
        private val logSeq = AtomicLong(1L)
        private val timeFormat = SimpleDateFormat("HH:mm:ss", Locale.US)

        @Volatile
        private var activeControllerPort: Int = AppConstants.DEFAULT_CONTROLLER_PORT

        private val ipcClients = CopyOnWriteArraySet<Messenger>()
        private val logSubscribers = CopyOnWriteArraySet<Messenger>()
        private val trafficSubscribers = CopyOnWriteArraySet<Messenger>()

        private fun sendIpcMessage(client: Messenger, what: Int, bundle: android.os.Bundle? = null) {
            try {
                val msg = Message.obtain(null, what)
                if (bundle != null) msg.data = bundle
                client.send(msg)
            } catch (_: DeadObjectException) {
                ipcClients.remove(client)
                logSubscribers.remove(client)
                trafficSubscribers.remove(client)
            } catch (e: Exception) {
                Log.w(TAG, "IPC broadcast failed: ${e.message}")
            }
        }

        private fun broadcastSnapshot(snap: VpnServiceSnapshot) {
            if (ipcClients.isEmpty()) return
            val bundle = VpnIpcContract.snapshotToBundle(
                snap = snap,
                controllerPort = activeControllerPort,
                controllerSecret = NetworkClients.sessionControllerSecret,
            )
            for (client in ipcClients) {
                sendIpcMessage(client, VpnIpcContract.MSG_SNAPSHOT, bundle)
            }
        }

        private fun broadcastTraffic(t: VpnTrafficSnapshot) {
            if (trafficSubscribers.isEmpty()) return
            val bundle = VpnIpcContract.trafficToBundle(t)
            for (client in trafficSubscribers) {
                sendIpcMessage(client, VpnIpcContract.MSG_TRAFFIC, bundle)
            }
        }

        private fun publishSnapshot(next: VpnServiceSnapshot) {
            _snapshot.value = next
            broadcastSnapshot(next)
        }

        private fun publishTraffic(next: VpnTrafficSnapshot) {
            if (_traffic.value == next) return
            _traffic.value = next
            broadcastTraffic(next)
        }

        fun currentLogsSnapshot(): List<LogEntry> = synchronized(logLock) { logRing.toList() }

        fun appendLog(level: String, payload: String, source: String = "app") {
            val entry = synchronized(logLock) {
                val timestamp = timeFormat.format(Date())
                val item = LogEntry(
                    id = logSeq.getAndIncrement(),
                    level = level,
                    payload = payload,
                    source = source,
                    time = timestamp,
                )
                if (logRing.size >= AppConstants.MAX_LOG_RING_ENTRIES) {
                    logRing.removeFirst()
                }
                logRing.addLast(item)
                item
            }
            if (logSubscribers.isNotEmpty()) {
                val bundle = VpnIpcContract.logEntryToBundle(entry)
                for (client in logSubscribers) {
                    sendIpcMessage(client, VpnIpcContract.MSG_LOG_ENTRY, bundle)
                }
            }
        }

        fun clearLogs() {
            synchronized(logLock) { logRing.clear() }
        }

        internal fun trimLogsForMemoryPressure(maxEntries: Int = 32) {
            val cap = maxEntries.coerceAtLeast(0)
            synchronized(logLock) {
                if (logSubscribers.isNotEmpty() || logRing.size <= cap) return
                while (logRing.size > cap) {
                    logRing.removeFirst()
                }
            }
        }

        fun startVpn(context: Context): Boolean {
            val intent = Intent(context, QzyriumVpnService::class.java).setAction(ACTION_START)
            return runCatching {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    context.startForegroundService(intent)
                } else {
                    context.startService(intent)
                }
                true
            }.onFailure {
                Log.e(TAG, "Failed to start VPN service: ${it.message}")
            }.getOrDefault(false)
        }

        fun stopVpn(context: Context) {
            val intent = Intent(context, QzyriumVpnService::class.java).setAction(ACTION_STOP)
            val sent = runCatching {
                context.startService(intent)
                true
            }.getOrDefault(false)
            if (!sent) {
                // Service wasn't running or background start was restricted; reset stale snapshot.
                // Only update the `:vpn` process snapshot & widget when running inside `:vpn`,
                // avoiding overwriting widget state with the main process's empty default snapshot.
                VpnIpcClient.markDisconnectedLocally()
                if (QzyriumAppWidgetProvider.isVpnProcess()) {
                    val cur = _snapshot.value
                    if (cur.state != VpnConnectionState.DISCONNECTED) {
                        publishSnapshot(
                            VpnServiceSnapshot(
                                state = VpnConnectionState.DISCONNECTED,
                                activeProfileName = cur.activeProfileName,
                                mode = cur.mode,
                            ),
                        )
                    }
                    QzyriumTileService.requestTileSync(context.applicationContext)
                }
            }
        }

        fun reloadVpn(context: Context) {
            val intent = Intent(context, QzyriumVpnService::class.java).setAction(ACTION_RELOAD)
            runCatching { context.startService(intent) }
                .onFailure { Log.w(TAG, "Reload VPN skipped: ${it.message}") }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lifecycleMutex = Mutex()
    private val tunLock = Any()
    private val recoveryLock = Any()
    private val isDestroyed = AtomicBoolean(false)
    private val isStopping = AtomicBoolean(false)
    private lateinit var repository: AppRepository
    private lateinit var processManager: MihomoProcessManager
    private lateinit var apiClient: MihomoApiClient
    private lateinit var notificationHelper: VpnNotificationHelper
    private lateinit var networkMonitor: UnderlyingNetworkMonitor
    private lateinit var trafficMonitor: VpnTrafficMonitor

    @Volatile
    private var vpnInterface: ParcelFileDescriptor? = null

    @Volatile
    private var activeEnableTun: Boolean = true

    @Volatile
    private var activeMixedPort: Int = AppConstants.DEFAULT_MIXED_PORT

    @Volatile
    private var activeTunIpv6: Boolean = false

    @Volatile
    private var activeTunSplitTunnelMode: SplitTunnelMode = SplitTunnelMode.DISABLED

    @Volatile
    private var activeTunSplitTunnelPackages: Set<String> = emptySet()

    @Volatile
    private var activeTunEngineName: String = ""

    @Volatile
    private var activeDirectTunStack: TunStack = TunStack.GVISOR

    @Volatile
    private var activeTunExcludeSelf: Boolean = true

    @Volatile
    private var protectServer: VpnProtectServer? = null

    private val transitionGen = AtomicLong(0L)

    @Volatile
    private var latestStartId: Int = 0

    @Volatile
    private var isScreenInteractive: Boolean = true

    @Volatile
    private var isDeviceIdle: Boolean = false

    private val coreStartCount = AtomicLong(0L)
    private val readinessProbeCount = AtomicLong(0L)
    private val reloadCount = AtomicLong(0L)

    private var screenReceiverRegistered: Boolean = false

    @Volatile
    private var activeTransitionJob: Job? = null

    @Volatile
    private var crashRecoveryJob: Job? = null

    @Volatile
    private var crashRetryCount: Int = 0

    @Volatile
    private var lastConnectedElapsedMs: Long = 0L

    private fun cancelCrashRecovery() {
        synchronized(recoveryLock) {
            crashRecoveryJob?.cancel()
            crashRecoveryJob = null
        }
    }

    private fun currentDiagnostics(): VpnDiagnosticsSnapshot = VpnDiagnosticsSnapshot(
        coreStarts = coreStartCount.get(),
        readinessProbes = readinessProbeCount.get(),
        reloads = reloadCount.get(),
        trafficMonitorActiveMs = if (::trafficMonitor.isInitialized) trafficMonitor.totalActiveDurationMs() else 0L,
        activeTunEngine = activeTunEngineName,
    )

    private fun publishServiceSnapshot(next: VpnServiceSnapshot) {
        publishSnapshot(next.copy(diagnostics = currentDiagnostics()))
    }

    private val screenStateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                Intent.ACTION_SCREEN_OFF -> {
                    isScreenInteractive = false
                    // Stop 1s WebSocket & evict idle loopback sockets while the screen is asleep.
                    trafficMonitor.suspendAndEvictSockets("Screen off")
                }
                Intent.ACTION_SCREEN_ON -> {
                    isScreenInteractive = true
                    if (!isDeviceIdle &&
                        trafficSubscribers.isNotEmpty() &&
                        _snapshot.value.state == VpnConnectionState.CONNECTED &&
                        processManager.isRunning()
                    ) {
                        trafficMonitor.syncTotalsAndOpen()
                    }
                }
                PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED -> {
                    val pm = getSystemService(PowerManager::class.java)
                    val idle = pm?.isDeviceIdleMode == true
                    isDeviceIdle = idle
                    if (idle) {
                        trafficMonitor.suspendAndEvictSockets("Device entered Doze")
                    } else if (
                        isScreenInteractive &&
                        trafficSubscribers.isNotEmpty() &&
                        _snapshot.value.state == VpnConnectionState.CONNECTED &&
                        processManager.isRunning() &&
                        !trafficMonitor.hasOpenSocket
                    ) {
                        trafficMonitor.syncTotalsAndOpen()
                    }
                }
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        repository = AppRepository(applicationContext)
        processManager = MihomoProcessManager(applicationContext)
        apiClient = MihomoApiClient()
        notificationHelper = VpnNotificationHelper(this)
        networkMonitor = UnderlyingNetworkMonitor(
            service = this,
            isConnected = { _snapshot.value.state == VpnConnectionState.CONNECTED },
            onNetworkSwitchedOrRecovered = {
                scope.launch {
                    apiClient.closeAllConnections()
                }
            },
        )
        trafficMonitor = VpnTrafficMonitor(
            scope = scope,
            apiClient = apiClient,
            isUiActive = { isScreenInteractive && !isDeviceIdle && trafficSubscribers.isNotEmpty() },
            isConnected = { _snapshot.value.state == VpnConnectionState.CONNECTED },
            isCoreConnected = { _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning() },
            currentTraffic = { _traffic.value },
            publishTraffic = ::publishTraffic,
        )
        val pm = getSystemService(PowerManager::class.java)
        isScreenInteractive = (pm?.isInteractive) != false
        isDeviceIdle = pm?.isDeviceIdleMode == true
        val screenFilter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_ON)
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED)
        }
        runCatching {
            ContextCompat.registerReceiver(
                this,
                screenStateReceiver,
                screenFilter,
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            screenReceiverRegistered = true
        }
        notificationHelper.createChannel()
        scope.launch {
            val lang = runCatching { repository.loadSettings().language }.getOrDefault("")
            if (lang.isNotEmpty()) {
                notificationHelper.setLanguage(lang)
                notificationHelper.createChannel()
            }
        }
    }

    private val ipcHandler = Handler(Looper.getMainLooper()) { msg ->
        if (isDestroyed.get()) return@Handler true
        when (msg.what) {
            VpnIpcContract.MSG_REGISTER_CLIENT -> {
                val client = msg.replyTo ?: return@Handler true
                ipcClients.add(client)
                sendIpcMessage(
                    client,
                    VpnIpcContract.MSG_SNAPSHOT,
                    VpnIpcContract.snapshotToBundle(
                        snap = _snapshot.value.copy(diagnostics = currentDiagnostics()),
                        controllerPort = activeControllerPort,
                        controllerSecret = NetworkClients.sessionControllerSecret,
                    ),
                )
                if (msg.arg1 == 1) {
                    logSubscribers.add(client)
                    sendIpcMessage(
                        client,
                        VpnIpcContract.MSG_LOGS_SNAPSHOT,
                        VpnIpcContract.logsSnapshotToBundle(currentLogsSnapshot()),
                    )
                }
                if (msg.arg2 == 1) {
                    trafficSubscribers.add(client)
                    sendIpcMessage(
                        client,
                        VpnIpcContract.MSG_TRAFFIC,
                        VpnIpcContract.trafficToBundle(_traffic.value),
                    )
                    if (isScreenInteractive && !isDeviceIdle && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning() && !trafficMonitor.hasOpenSocket) {
                        trafficMonitor.syncTotalsAndOpen()
                    }
                }
                true
            }
            VpnIpcContract.MSG_UNREGISTER_CLIENT -> {
                val client = msg.replyTo
                if (client != null) {
                    ipcClients.remove(client)
                    logSubscribers.remove(client)
                    trafficSubscribers.remove(client)
                }
                if (trafficSubscribers.isEmpty()) {
                    // Zero background polling, WebSocket wakeups, or idle OkHttp timers when UI is hidden.
                    trafficMonitor.suspendAndEvictSockets("UI detached")
                }
                true
            }
            VpnIpcContract.MSG_SET_TRAFFIC_SUBSCRIBED -> {
                val client = msg.replyTo ?: return@Handler true
                if (msg.arg1 == 1) {
                    val newlyAdded = trafficSubscribers.add(client)
                    if (newlyAdded) {
                        sendIpcMessage(
                            client,
                            VpnIpcContract.MSG_TRAFFIC,
                            VpnIpcContract.trafficToBundle(_traffic.value),
                        )
                    }
                    if (isScreenInteractive && !isDeviceIdle && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning() && !trafficMonitor.hasOpenSocket) {
                        trafficMonitor.syncTotalsAndOpen()
                    }
                } else {
                    trafficSubscribers.remove(client)
                    if (trafficSubscribers.isEmpty()) {
                        trafficMonitor.suspendAndEvictSockets("Traffic unsubscribed")
                    }
                }
                true
            }
            VpnIpcContract.MSG_SET_LOGS_SUBSCRIBED -> {
                val client = msg.replyTo ?: return@Handler true
                if (msg.arg1 == 1) {
                    logSubscribers.add(client)
                    sendIpcMessage(
                        client,
                        VpnIpcContract.MSG_LOGS_SNAPSHOT,
                        VpnIpcContract.logsSnapshotToBundle(currentLogsSnapshot()),
                    )
                } else {
                    logSubscribers.remove(client)
                }
                true
            }
            VpnIpcContract.MSG_CLEAR_LOGS -> {
                clearLogs()
                true
            }
            VpnIpcContract.MSG_UPDATE_MODE -> {
                val wire = msg.data?.getString(VpnIpcContract.KEY_MODE)
                val newMode = RoutingMode.fromWire(wire)
                val cur = _snapshot.value
                if (cur.mode != newMode) {
                    publishServiceSnapshot(cur.copy(mode = newMode))
                    if (cur.state == VpnConnectionState.CONNECTED) {
                        notificationHelper.updateConnected(
                            profileName = cur.activeProfileName,
                            mode = newMode,
                            enableTun = activeEnableTun,
                            mixedPort = activeMixedPort,
                        )
                    }
                }
                true
            }
            else -> false
        }
    }

    private val ipcMessenger = Messenger(ipcHandler)

    override fun onBind(intent: Intent?): IBinder? {
        if (intent?.action == VpnIpcContract.ACTION_BIND_IPC) {
            return ipcMessenger.binder
        }
        return super.onBind(intent)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        latestStartId = startId
        when (intent?.action) {
            ACTION_STOP -> {
                isStopping.set(true)
                val myGen = transitionGen.incrementAndGet()
                cancelCrashRecovery()
                activeTransitionJob?.cancel()
                val cur = _snapshot.value
                if (cur.state.isActive) {
                    publishTraffic(VpnTrafficSnapshot())
                    publishServiceSnapshot(
                        VpnServiceSnapshot(
                            state = VpnConnectionState.DISCONNECTED,
                            activeProfileName = cur.activeProfileName,
                            mode = cur.mode,
                        ),
                    )
                    QzyriumTileService.requestTileSync(applicationContext)
                }
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
                        crashRetryCount = 0
                        stopTunnelLocked(stopSelfService = true, expectedGen = myGen, stopStartId = startId)
                    }
                }
                return START_NOT_STICKY
            }
            ACTION_RELOAD -> {
                if (isStopping.get()) {
                    return START_NOT_STICKY
                }
                reloadCount.incrementAndGet()
                val myGen = transitionGen.incrementAndGet()
                cancelCrashRecovery()
                activeTransitionJob?.cancel()
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
                        crashRetryCount = 0
                        val curState = _snapshot.value.state
                        if (curState.isActive) {
                            // Keep tun0 active during reload to eliminate the cleartext traffic
                            // leak window while Mihomo restarts; establishTunInterfaceLocked
                            // atomically swaps tun0 if TUN parameters changed.
                            startTunnelLocked(expectedGen = myGen, preserveTunForReload = true)
                        } else if (transitionGen.get() == myGen) {
                            val hasLiveMedia = processManager.isRunning() ||
                                synchronized(tunLock) { vpnInterface != null || HevTunBridge.isRunning }
                            if (hasLiveMedia) {
                                stopTunnelLocked(stopSelfService = true, expectedGen = myGen, stopStartId = startId)
                            } else {
                                stopSelf(startId)
                            }
                        }
                    }
                }
                return START_NOT_STICKY
            }
            ACTION_START, VpnService.SERVICE_INTERFACE -> {
                isStopping.set(false)
                val myGen = transitionGen.incrementAndGet()
                cancelCrashRecovery()
                val entered = notificationHelper.enterForeground(
                    notificationHelper.getString(R.string.vpn_status_connecting),
                    "",
                )
                if (!entered) {
                    val msg = "Failed to enter foreground service state; aborting VPN startup"
                    appendLog("error", msg, "app")
                    val cur = _snapshot.value
                    publishServiceSnapshot(
                        VpnServiceSnapshot(
                            state = VpnConnectionState.ERROR,
                            activeProfileName = cur.activeProfileName,
                            mode = cur.mode,
                            errorMessage = msg,
                        ),
                    )
                    QzyriumTileService.requestTileSync(applicationContext)
                    stopSelf(startId)
                    return START_NOT_STICKY
                }
                val cur = _snapshot.value
                if (cur.state != VpnConnectionState.CONNECTING) {
                    publishServiceSnapshot(
                        VpnServiceSnapshot(
                            state = VpnConnectionState.CONNECTING,
                            activeProfileName = cur.activeProfileName,
                            mode = cur.mode,
                        ),
                    )
                    QzyriumTileService.requestTileSync(applicationContext)
                }
                activeTransitionJob?.cancel()
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
                        crashRetryCount = 0
                        if (transitionGen.get() == myGen) {
                            startTunnelLocked(expectedGen = myGen)
                        }
                    }
                }
                return START_NOT_STICKY
            }
            else -> {
                // Null intent (unexpected system restart): do not call startForeground from background.
                stopSelf(startId)
                return START_NOT_STICKY
            }
        }
    }

    override fun onRevoke() {
        isStopping.set(true)
        transitionGen.incrementAndGet()
        cancelCrashRecovery()
        activeTransitionJob?.cancel()
        crashRetryCount = 0
        // Immediately tear down active media because Android will not call onDestroy() while UI is bound.
        networkMonitor.unregister()
        trafficMonitor.close("VPN revoked")
        stopProtectServerLocked()
        synchronized(tunLock) {
            HevTunBridge.stop()
            runCatching { vpnInterface?.close() }
            vpnInterface = null
            activeTunIpv6 = false
            activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
            activeTunSplitTunnelPackages = emptySet()
            activeTunExcludeSelf = true
        }
        activeTunEngineName = ""
        processManager.stopImmediate()
        val cur = _snapshot.value
        if (cur.state != VpnConnectionState.DISCONNECTED) {
            publishTraffic(VpnTrafficSnapshot())
            publishServiceSnapshot(
                VpnServiceSnapshot(
                    state = VpnConnectionState.DISCONNECTED,
                    activeProfileName = cur.activeProfileName,
                    mode = cur.mode,
                ),
            )
            QzyriumTileService.requestTileSync(applicationContext)
        }
        appendLog("info", "Qzyrium VPN stopped", "app")
        stopForeground(STOP_FOREGROUND_REMOVE)
        // Serialize a final cleanup after any in-flight start/recovery releases lifecycleMutex.
        scope.launch {
            lifecycleMutex.withLock {
                if (isStopping.get() || isDestroyed.get()) {
                    teardownMediaLocked()
                    processManager.stopImmediate()
                }
            }
        }
        super.onRevoke()
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        // `10` matches legacy `TRIM_MEMORY_RUNNING_LOW` for pre-API 34 foreground services.
        val shouldTrim = level >= android.content.ComponentCallbacks2.TRIM_MEMORY_BACKGROUND ||
            (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE && level >= 10)
        if (shouldTrim) {
            trimLogsForMemoryPressure(32)
            scope.launch {
                if (::apiClient.isInitialized) {
                    apiClient.evictIdleConnections()
                }
                NetworkClients.evictSharedPool()
            }
        }
    }

    override fun onDestroy() {
        isStopping.set(true)
        isDestroyed.set(true)
        transitionGen.incrementAndGet()
        cancelCrashRecovery()
        activeTransitionJob?.cancel()
        networkMonitor.unregister()
        if (screenReceiverRegistered) {
            runCatching { unregisterReceiver(screenStateReceiver) }
            screenReceiverRegistered = false
        }
        trafficMonitor.close("Service destroyed")
        stopProtectServerLocked()
        synchronized(tunLock) {
            HevTunBridge.stop()
            runCatching { vpnInterface?.close() }
            vpnInterface = null
            activeTunIpv6 = false
            activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
            activeTunSplitTunnelPackages = emptySet()
            activeTunExcludeSelf = true
        }
        activeTunEngineName = ""
        processManager.stopImmediate()
        val cur = _snapshot.value
        if (cur.state.isActive) {
            publishTraffic(VpnTrafficSnapshot())
            publishServiceSnapshot(
                VpnServiceSnapshot(
                    state = VpnConnectionState.DISCONNECTED,
                    activeProfileName = cur.activeProfileName,
                    mode = cur.mode,
                ),
            )
            QzyriumTileService.requestTileSync(applicationContext)
        }
        ipcClients.clear()
        logSubscribers.clear()
        trafficSubscribers.clear()
        ipcHandler.removeCallbacksAndMessages(null)
        scope.cancel()
        super.onDestroy()
    }

    private suspend fun startTunnelLocked(
        expectedGen: Long,
        preserveTunForReload: Boolean = false,
    ) {
        try {
            startTunnelBodyLocked(expectedGen, preserveTunForReload = preserveTunForReload)
        } catch (e: CancellationException) {
            teardownMediaLocked()
            throw e
        }
    }

    private suspend fun startTunnelBodyLocked(
        expectedGen: Long,
        preserveTunForReload: Boolean = false,
    ) {
        if (isDestroyed.get() || transitionGen.get() != expectedGen) {
            teardownMediaLocked()
            return
        }
        val settings = repository.loadSettings()
        if (preserveTunForReload) {
            // Stop previous core and traffic stream while preserving tun0 if TUN stays enabled,
            // preventing a cleartext leak window while Mihomo reloads.
            trafficMonitor.close("Reloading VPN")
            publishTraffic(VpnTrafficSnapshot())
            notificationHelper.resetCache()
            processManager.stop()
            if (!settings.enableTun) {
                networkMonitor.unregister()
                synchronized(tunLock) {
                    HevTunBridge.stop()
                    runCatching { vpnInterface?.close() }
                    vpnInterface = null
                    activeTunIpv6 = false
                    activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
                    activeTunSplitTunnelPackages = emptySet()
                    activeTunExcludeSelf = true
                }
                stopProtectServerLocked()
                activeTunEngineName = ""
            }
        } else if (vpnInterface != null || processManager.isRunning() || networkMonitor.isRegistered) {
            // Ensure any previous TUN/HevTunBridge/trafficSocket is torn down cleanly on repeated ACTION_START
            teardownMediaLocked()
        }
        notificationHelper.setLanguage(settings.language)
        notificationHelper.createChannel()
        val activePair = repository.getActiveProfileWithYaml()
        if (activePair == null) {
            failAndStopLocked("No active profile configured", settings, "", expectedGen)
            return
        }

        val (profile, yaml) = activePair
        activeControllerPort = settings.controllerPort
        activeEnableTun = settings.enableTun
        activeMixedPort = settings.mixedPort
        apiClient.port = settings.controllerPort
        publishServiceSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.CONNECTING,
                activeProfileName = profile.name,
                mode = settings.mode,
            ),
        )
        notificationHelper.update(
            title = notificationHelper.getString(R.string.vpn_status_connecting),
            detail = profile.name,
        )
        QzyriumTileService.requestTileSync(applicationContext)
        appendLog("info", "Starting Qzyrium VPN with profile '${profile.name}'", "app")

        // Direct Mihomo TUN mode passes tunFd directly into libmihomo.so (zero HEV / zero 250ms lwIP timer).
        // On failure (unless cancelled or TUN establish itself failed), fall back seamlessly to HevTunBridge.
        var startedDirect = false
        if (settings.enableTun && settings.tunEngine == TunEngine.MIHOMO_DIRECT) {
            val directRes = startDirectMihomoTunLocked(
                yaml = yaml,
                settings = settings,
                customRules = profile.customRules,
                profileName = profile.name,
                expectedGen = expectedGen,
            )
            if (directRes.isSuccess) {
                startedDirect = true
            } else {
                val err = directRes.exceptionOrNull()
                if (err is CancellationException) throw err
                val errMsg = err?.message ?: "Direct TUN failed"
                if (errMsg == "Failed to establish Android TUN interface") {
                    failAndStopLocked(errMsg, settings, profile.name, expectedGen)
                    return
                }
                appendLog(
                    "warning",
                    "Direct Mihomo TUN unavailable ($errMsg); falling back to HevTunBridge",
                    "app",
                )
            }
        }

        if (!startedDirect) {
            stopProtectServerLocked()
            // Start Mihomo first so 127.0.0.1:mixedPort is accepting traffic before TUN routes activate
            val started = startMihomoAndAwaitControllerLocked(
                yaml = yaml,
                settings = settings,
                customRules = profile.customRules,
                expectedGen = expectedGen,
                directTunFd = null,
            )

            if (started.isFailure) {
                val err = started.exceptionOrNull()
                if (err is CancellationException) throw err
                failAndStopLocked(
                    err?.message ?: "Core failed to start",
                    settings,
                    profile.name,
                    expectedGen,
                )
                return
            }

            if (settings.enableTun) {
                if (!ensureTunAndBridgeLocked(settings, profile.name, expectedGen)) {
                    return
                }
                activeTunEngineName = "hev"
            } else {
                activeTunEngineName = "proxy"
            }
        }

        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
            teardownMediaLocked()
            return
        }

        lastConnectedElapsedMs = SystemClock.elapsedRealtime()
        publishTraffic(VpnTrafficSnapshot())
        publishServiceSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.CONNECTED,
                activeProfileName = profile.name,
                mode = settings.mode,
                connectedSinceMs = System.currentTimeMillis(),
            ),
        )
        notificationHelper.updateConnected(
            profileName = profile.name,
            mode = settings.mode,
            enableTun = settings.enableTun,
            mixedPort = settings.mixedPort,
        )
        if (isScreenInteractive && !isDeviceIdle && trafficSubscribers.isNotEmpty()) {
            trafficMonitor.open()
        }
        QzyriumTileService.requestTileSync(applicationContext)
    }

    private fun ensureProtectServerLocked(): Result<VpnProtectServer> {
        val existing = protectServer
        if (existing != null && existing.isRunning()) {
            return Result.success(existing)
        }
        existing?.stop()
        val sockFile = java.io.File(repository.runDir, "protect.sock")
        val created = VpnProtectServer(sockFile) { fd -> protect(fd) }
        return created.start().map {
            protectServer = created
            created
        }.onFailure { err ->
            Log.e(TAG, "Failed to start VpnProtectServer", err)
            protectServer = null
        }
    }

    private fun stopProtectServerLocked() {
        val srv = protectServer
        protectServer = null
        srv?.stop()
        if (::repository.isInitialized) {
            runCatching { java.io.File(repository.runDir, "protect.sock").delete() }
        }
    }

    private suspend fun startDirectMihomoTunLocked(
        yaml: String,
        settings: AppSettings,
        customRules: List<CustomRuleItem>,
        profileName: String,
        expectedGen: Long,
    ): Result<Unit> {
        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
            teardownMediaLocked()
            return Result.failure(CancellationException("VPN startup cancelled"))
        }
        val candidateStacks = resolveDirectTunCandidateStacks(
            preferred = settings.tunStack,
            hasProtectHook = processManager.supportsProtectHook(),
            onMissingProtectHook = {
                appendLog(
                    "warning",
                    "libmihomo.so lacks ${MihomoProcessManager.PROTECT_HOOK_MARKER} hook; using gvisor stack",
                    "app",
                )
            },
        )
        var lastError: Throwable? = null
        for ((idx, stack) in candidateStacks.withIndex()) {
            if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                teardownMediaLocked()
                return Result.failure(CancellationException("VPN startup cancelled"))
            }
            val needProtect = stack != TunStack.GVISOR
            val excludeSelf = !needProtect
            val server: VpnProtectServer? = if (needProtect) {
                val res = ensureProtectServerLocked()
                if (res.isFailure) {
                    val err = res.exceptionOrNull() ?: IllegalStateException("Failed to start protect socket server")
                    lastError = err
                    if (idx < candidateStacks.lastIndex) {
                        appendLog(
                            "warning",
                            "Direct Mihomo TUN stack=${stack.wireValue} failed (${err.message}); retrying with ${candidateStacks[idx + 1].wireValue}",
                            "app",
                        )
                    }
                    continue
                }
                res.getOrThrow().also { it.resetHandshake() }
            } else {
                stopProtectServerLocked()
                null
            }

            val pfd = synchronized(tunLock) {
                if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                    null
                } else {
                    val current = vpnInterface
                    if (current != null && activeTunExcludeSelf == excludeSelf &&
                        activeTunIpv6 == settings.ipv6 &&
                        activeTunSplitTunnelMode == settings.splitTunnelMode &&
                        activeTunSplitTunnelPackages == settings.splitTunnelPackages.toSet()
                    ) {
                        current
                    } else {
                        establishTunInterfaceLocked(settings, excludeSelf = excludeSelf)
                    }
                }
            }
            if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                teardownMediaLocked()
                return Result.failure(CancellationException("VPN startup cancelled"))
            }
            if (pfd == null) {
                stopProtectServerLocked()
                return Result.failure(IllegalStateException("Failed to establish Android TUN interface"))
            }

            val tunStartError = java.util.concurrent.atomic.AtomicReference<String?>(null)
            val started = startMihomoAndAwaitControllerLocked(
                yaml = yaml,
                settings = settings,
                customRules = customRules,
                expectedGen = expectedGen,
                directTunFd = pfd.fd,
                directTunStackOverride = stack,
                protectSocketPath = server?.socketPath,
                onTunStartError = { errLine -> tunStartError.compareAndSet(null, errLine) },
            )
            val verifiedErr = if (started.isSuccess) {
                when (
                    val verification = verifyDirectTunActivation(
                        isCancelled = {
                            isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen
                        },
                        isProcessRunning = { processManager.isRunning() },
                        hasTunStartError = { tunStartError.get() != null },
                        getTunStartError = { tunStartError.get() },
                        probeTunEnabled = { apiClient.isTunEnabled() },
                        needProtect = needProtect,
                        isProtectHandshakeReceived = { server?.handshakeReceived?.get() == true },
                        phaseLabel = "startup",
                    )
                ) {
                    DirectTunVerification.Active -> null
                    is DirectTunVerification.Failed -> verification.reason
                    DirectTunVerification.Cancelled -> {
                        processManager.stop()
                        stopProtectServerLocked()
                        synchronized(tunLock) {
                            runCatching { pfd.close() }
                            if (vpnInterface === pfd) vpnInterface = null
                            activeTunIpv6 = false
                            activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
                            activeTunSplitTunnelPackages = emptySet()
                            activeTunExcludeSelf = true
                        }
                        activeTunEngineName = ""
                        return Result.failure(CancellationException("VPN startup cancelled"))
                    }
                }
            } else {
                null
            }
            if (started.isSuccess && verifiedErr == null) {
                synchronized(tunLock) {
                    activeTunIpv6 = settings.ipv6
                    activeTunSplitTunnelMode = settings.splitTunnelMode
                    activeTunSplitTunnelPackages = settings.splitTunnelPackages.toSet()
                    activeTunExcludeSelf = excludeSelf
                }
                activeDirectTunStack = stack
                activeTunEngineName = "direct-tun (${stack.wireValue})"
                networkMonitor.register()
                appendLog(
                    "info",
                    "Direct Mihomo TUN active (${stack.wireValue}, fd=${pfd.fd}, protect=$needProtect, zero-HEV)",
                    "app",
                )
                return Result.success(Unit)
            }
            val err = started.exceptionOrNull()
            processManager.stop()
            if (err is CancellationException) {
                stopProtectServerLocked()
                synchronized(tunLock) {
                    runCatching { pfd.close() }
                    if (vpnInterface === pfd) vpnInterface = null
                    activeTunIpv6 = false
                    activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
                    activeTunSplitTunnelPackages = emptySet()
                    activeTunExcludeSelf = true
                }
                activeTunEngineName = ""
                return Result.failure(err)
            }
            val failureMsg = verifiedErr ?: err?.message ?: "Direct Mihomo TUN core failed to start"
            lastError = IllegalStateException(failureMsg)
            if (idx < candidateStacks.lastIndex) {
                val nextStack = candidateStacks[idx + 1]
                appendLog(
                    "warning",
                    "Direct Mihomo TUN stack=${stack.wireValue} failed ($failureMsg); retrying with ${nextStack.wireValue}",
                    "app",
                )
            }
        }
        stopProtectServerLocked()
        synchronized(tunLock) {
            runCatching { vpnInterface?.close() }
            vpnInterface = null
            activeTunIpv6 = false
            activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
            activeTunSplitTunnelPackages = emptySet()
            activeTunExcludeSelf = true
        }
        activeTunEngineName = ""
        return Result.failure(lastError ?: IllegalStateException("Direct Mihomo TUN core failed to start"))
    }

    private suspend fun startMihomoAndAwaitControllerLocked(
        yaml: String,
        settings: AppSettings,
        customRules: List<CustomRuleItem>,
        expectedGen: Long,
        directTunFd: Int? = null,
        directTunStackOverride: TunStack? = null,
        protectSocketPath: String? = null,
        onTunStartError: ((String) -> Unit)? = null,
    ): Result<Unit> {
        coreStartCount.incrementAndGet()
        val started = processManager.start(
            runDir = repository.runDir,
            profileYaml = yaml,
            settings = settings,
            customRules = customRules,
            directTunFd = directTunFd,
            directTunStackOverride = directTunStackOverride,
            protectSocketPath = protectSocketPath,
            onLogLine = { lvl, line ->
                if (directTunFd != null && line.contains("Start TUN listening error:", ignoreCase = true)) {
                    onTunStartError?.invoke(line)
                }
                val verboseAllowed = (isScreenInteractive && !isDeviceIdle) || logSubscribers.isNotEmpty()
                if (verboseAllowed || MihomoProcessManager.isHighSeverityLogLevel(lvl)) {
                    appendLog(lvl, line, "mihomo")
                }
            },
            shouldAcceptVerboseLogs = { (isScreenInteractive && !isDeviceIdle) || logSubscribers.isNotEmpty() },
            onUnexpectedExit = { code ->
                handleUnexpectedCoreExit(code, expectedGen)
            },
        )
        if (started.isFailure) {
            return Result.failure(started.exceptionOrNull() ?: IllegalStateException("Core failed to start"))
        }

        // Wait up to 8s for Clash External Controller readiness, stopping on first success.
        val readiness = awaitControllerReady(
            isCancelled = {
                isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen
            },
            isProcessRunning = { processManager.isRunning() },
            onProbeAttempt = { readinessProbeCount.incrementAndGet() },
            probeVersion = { apiClient.getVersion() },
        )

        when (readiness) {
            ControllerReadyResult.CANCELLED -> {
                processManager.stop()
                return Result.failure(CancellationException("VPN startup cancelled"))
            }
            ControllerReadyResult.PROCESS_EXITED -> {
                return Result.failure(
                    IllegalStateException("VPN core exited during startup. Check Logs for details."),
                )
            }
            ControllerReadyResult.TIMED_OUT -> {
                processManager.stop()
                return Result.failure(
                    IllegalStateException("VPN core controller did not respond in time."),
                )
            }
            ControllerReadyResult.READY -> Unit
        }
        for ((group, node) in settings.selectedGroupProxies) {
            if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                processManager.stop()
                return Result.failure(CancellationException("VPN startup cancelled"))
            }
            if (node.isNotBlank()) {
                apiClient.selectProxy(group, node)
            }
        }
        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
            processManager.stop()
            return Result.failure(CancellationException("VPN startup cancelled"))
        }
        apiClient.setMode(settings.mode)
        return Result.success(Unit)
    }

    private fun ensureTunAndBridgeLocked(
        settings: AppSettings,
        profileName: String,
        expectedGen: Long,
    ): Boolean {
        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
            teardownMediaLocked()
            return false
        }
        var establishedFd = -1
        var tunFailed = false
        var bridgeFailed = false
        var aborted = false
        synchronized(tunLock) {
            if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                aborted = true
            } else {
                val pfd = establishTunInterfaceLocked(settings)
                if (pfd == null) {
                    if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                        aborted = true
                    } else {
                        tunFailed = true
                    }
                } else if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                    runCatching { pfd.close() }
                    if (vpnInterface === pfd) vpnInterface = null
                    aborted = true
                } else {
                    val bridged = HevTunBridge.start(
                        runDir = repository.runDir,
                        tunFd = pfd.fd,
                        socksPort = settings.mixedPort,
                        mtu = AppConstants.TUN_MTU,
                        enableIpv6 = settings.ipv6,
                    )
                    if (!bridged) {
                        HevTunBridge.stop()
                        runCatching { pfd.close() }
                        if (vpnInterface === pfd) vpnInterface = null
                        bridgeFailed = true
                    } else {
                        activeTunIpv6 = settings.ipv6
                        activeTunSplitTunnelMode = settings.splitTunnelMode
                        activeTunSplitTunnelPackages = settings.splitTunnelPackages.toSet()
                        establishedFd = pfd.fd
                    }
                }
            }
        }
        if (aborted) {
            teardownMediaLocked()
            return false
        }
        if (tunFailed) {
            failAndStopLocked("Failed to establish Android TUN interface", settings, profileName, expectedGen)
            return false
        }
        if (bridgeFailed) {
            // Never leave an unbridged default-route TUN open (it black-holes all device traffic).
            failAndStopLocked(
                "TUN bridge (libhev-socks5-tunnel.so) failed to start. Switch to Proxy mode in Settings or rebuild APK with TUN library.",
                settings,
                profileName,
                expectedGen,
            )
            return false
        }
        networkMonitor.register()
        appendLog("info", "HevTunBridge active: TUN fd=$establishedFd -> 127.0.0.1:${settings.mixedPort}", "app")
        return true
    }

    private fun handleUnexpectedCoreExit(code: Int, expectedGen: Long) {
        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) return
        synchronized(recoveryLock) {
            if (crashRecoveryJob?.isActive == true) return
            crashRecoveryJob = scope.launch {
                recoverFromUnexpectedExit(code, expectedGen)
            }
        }
    }

    private suspend fun recoverFromUnexpectedExit(initialCode: Int, expectedGen: Long) {
        try {
            var activeProfileName = ""
            var shouldRetry = false
            lifecycleMutex.withLock {
                if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) return
                val cur = _snapshot.value
                if (cur.state != VpnConnectionState.CONNECTED) return
                activeProfileName = cur.activeProfileName

                val uptimeMs = SystemClock.elapsedRealtime() - lastConnectedElapsedMs
                if (lastConnectedElapsedMs > 0L && uptimeMs >= HEALTHY_UPTIME_RESET_MS) {
                    crashRetryCount = 0
                }

                if (crashRetryCount >= CRASH_RETRY_BACKOFF_MS.size) {
                    val msg = "VPN core exited unexpectedly (code $initialCode) after ${CRASH_RETRY_BACKOFF_MS.size} restart attempts"
                    appendLog("error", msg, "app")
                    teardownMediaLocked()
                    publishServiceSnapshot(
                        VpnServiceSnapshot(
                            state = VpnConnectionState.ERROR,
                            activeProfileName = cur.activeProfileName,
                            mode = cur.mode,
                            errorMessage = msg,
                        ),
                    )
                    QzyriumTileService.requestTileSync(applicationContext)
                    if (transitionGen.get() == expectedGen) {
                        stopForeground(STOP_FOREGROUND_REMOVE)
                        stopSelf(latestStartId)
                    }
                    return
                }

                // Keep tun0 and HevTunBridge intact during bounded restart attempts to avoid
                // traffic leaks and unnecessary TUN teardown; close controller traffic WebSocket only.
                trafficMonitor.close("Core crashed; restarting")
                publishServiceSnapshot(
                    VpnServiceSnapshot(
                        state = VpnConnectionState.CONNECTING,
                        activeProfileName = cur.activeProfileName,
                        mode = cur.mode,
                    ),
                )
                notificationHelper.update(
                    title = notificationHelper.getString(R.string.vpn_status_connecting),
                    detail = cur.activeProfileName,
                    force = true,
                )
                QzyriumTileService.requestTileSync(applicationContext)
                shouldRetry = true
            }
            if (!shouldRetry) return

            while (crashRetryCount < CRASH_RETRY_BACKOFF_MS.size) {
                if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) return
                val attemptIndex = crashRetryCount
                val backoffMs = CRASH_RETRY_BACKOFF_MS[attemptIndex]
                crashRetryCount = attemptIndex + 1
                val attemptNum = attemptIndex + 1
                val maxAttempts = CRASH_RETRY_BACKOFF_MS.size
                appendLog(
                    "warning",
                    "VPN core exited unexpectedly (code $initialCode); restarting in ${backoffMs / 1000}s (attempt $attemptNum/$maxAttempts)",
                    "app",
                )

                delay(backoffMs)

                if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) return

                var recovered = false
                var restartFinishedPermanently = false
                lifecycleMutex.withLock {
                    if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) return
                    val settings = repository.loadSettings()
                    notificationHelper.setLanguage(settings.language)
                    val activePair = repository.getActiveProfileWithYaml()
                    if (activePair == null) {
                        failAndStopLocked("No active profile configured", settings, activeProfileName, expectedGen)
                        restartFinishedPermanently = true
                        return@withLock
                    }
                    val (profile, yaml) = activePair
                    activeProfileName = profile.name
                    apiClient.port = settings.controllerPort

                    val hevAlreadyLive = HevTunBridge.isRunning && activeTunEngineName == "hev"
                    val wantDirectTun = settings.enableTun && settings.tunEngine == TunEngine.MIHOMO_DIRECT && !hevAlreadyLive
                    val existingDirectPfd = if (wantDirectTun) {
                        val expectedExcludeSelf = activeDirectTunStack == TunStack.GVISOR
                        synchronized(tunLock) {
                            val pfd = vpnInterface
                            val paramsMatch = pfd != null &&
                                !HevTunBridge.isRunning &&
                                activeTunExcludeSelf == expectedExcludeSelf &&
                                activeTunIpv6 == settings.ipv6 &&
                                activeTunSplitTunnelMode == settings.splitTunnelMode &&
                                activeTunSplitTunnelPackages == settings.splitTunnelPackages.toSet()
                            if (paramsMatch) pfd else null
                        }
                    } else {
                        null
                    }
                    val (restartResult, usedDirectTun) = if (wantDirectTun) {
                        val directRes = if (existingDirectPfd != null) {
                            val needProtect = activeDirectTunStack != TunStack.GVISOR
                            val serverRes: Result<VpnProtectServer?> = if (needProtect) {
                                ensureProtectServerLocked().map { srv ->
                                    srv.resetHandshake()
                                    srv
                                }
                            } else {
                                stopProtectServerLocked()
                                Result.success(null)
                            }
                            if (serverRes.isFailure) {
                                Result.failure(serverRes.exceptionOrNull() ?: IllegalStateException("Failed to start protect socket server"))
                            } else {
                                val srv = serverRes.getOrNull()
                                val tunStartError = java.util.concurrent.atomic.AtomicReference<String?>(null)
                                val restartDirect = startMihomoAndAwaitControllerLocked(
                                    yaml = yaml,
                                    settings = settings,
                                    customRules = profile.customRules,
                                    expectedGen = expectedGen,
                                    directTunFd = existingDirectPfd.fd,
                                    directTunStackOverride = activeDirectTunStack,
                                    protectSocketPath = srv?.socketPath,
                                    onTunStartError = { errLine -> tunStartError.compareAndSet(null, errLine) },
                                )
                                if (restartDirect.isSuccess) {
                                    when (
                                        val verification = verifyDirectTunActivation(
                                            isCancelled = {
                                                isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen
                                            },
                                            isProcessRunning = { processManager.isRunning() },
                                            hasTunStartError = { tunStartError.get() != null },
                                            getTunStartError = { tunStartError.get() },
                                            probeTunEnabled = { apiClient.isTunEnabled() },
                                            needProtect = needProtect,
                                            isProtectHandshakeReceived = { srv?.handshakeReceived?.get() == true },
                                            phaseLabel = "restart",
                                        )
                                    ) {
                                        DirectTunVerification.Cancelled -> {
                                            processManager.stop()
                                            Result.failure(CancellationException("VPN startup cancelled"))
                                        }
                                        is DirectTunVerification.Failed -> {
                                            processManager.stop()
                                            Result.failure(IllegalStateException(verification.reason))
                                        }
                                        DirectTunVerification.Active -> {
                                            activeTunEngineName = "direct-tun (${activeDirectTunStack.wireValue})"
                                            restartDirect
                                        }
                                    }
                                } else {
                                    restartDirect
                                }
                            }
                        } else {
                            startDirectMihomoTunLocked(
                                yaml = yaml,
                                settings = settings,
                                customRules = profile.customRules,
                                profileName = profile.name,
                                expectedGen = expectedGen,
                            )
                        }
                        if (directRes.isSuccess) {
                            directRes to true
                        } else {
                            val err = directRes.exceptionOrNull()
                            if (err is CancellationException) throw err
                            activeTunEngineName = ""
                            stopProtectServerLocked()
                            synchronized(tunLock) {
                                runCatching { vpnInterface?.close() }
                                vpnInterface = null
                                activeTunIpv6 = false
                                activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
                                activeTunSplitTunnelPackages = emptySet()
                                activeTunExcludeSelf = true
                            }
                            appendLog(
                                "warning",
                                "Direct Mihomo TUN restart failed (${err?.message}); falling back to HevTunBridge",
                                "app",
                            )
                            val hevRes = startMihomoAndAwaitControllerLocked(
                                yaml = yaml,
                                settings = settings,
                                customRules = profile.customRules,
                                expectedGen = expectedGen,
                                directTunFd = null,
                            )
                            hevRes to false
                        }
                    } else {
                        if (!synchronized(tunLock) { HevTunBridge.isRunning }) {
                            activeTunEngineName = ""
                        }
                        stopProtectServerLocked()
                        val hevRes = startMihomoAndAwaitControllerLocked(
                            yaml = yaml,
                            settings = settings,
                            customRules = profile.customRules,
                            expectedGen = expectedGen,
                            directTunFd = null,
                        )
                        hevRes to false
                    }
                    if (restartResult.isSuccess) {
                        if (isDestroyed.get() || isStopping.get() || transitionGen.get() != expectedGen) {
                            teardownMediaLocked()
                            restartFinishedPermanently = true
                            return@withLock
                        }
                        if (settings.enableTun) {
                            val usingDirect = usedDirectTun && synchronized(tunLock) {
                                vpnInterface != null && !HevTunBridge.isRunning
                            }
                            if (!usingDirect) {
                                stopProtectServerLocked()
                                val tunStillHealthy = synchronized(tunLock) {
                                    vpnInterface != null &&
                                        HevTunBridge.isRunning &&
                                        activeTunExcludeSelf &&
                                        activeMixedPort == settings.mixedPort &&
                                        activeTunIpv6 == settings.ipv6 &&
                                        activeTunSplitTunnelMode == settings.splitTunnelMode &&
                                        activeTunSplitTunnelPackages == settings.splitTunnelPackages.toSet()
                                }
                                if (!tunStillHealthy && !ensureTunAndBridgeLocked(settings, profile.name, expectedGen)) {
                                    restartFinishedPermanently = true
                                    return@withLock
                                }
                                activeTunEngineName = "hev"
                            }
                        } else {
                            stopProtectServerLocked()
                            networkMonitor.unregister()
                            synchronized(tunLock) {
                                HevTunBridge.stop()
                                runCatching { vpnInterface?.close() }
                                vpnInterface = null
                                activeTunIpv6 = false
                                activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
                                activeTunSplitTunnelPackages = emptySet()
                                activeTunExcludeSelf = true
                            }
                            activeTunEngineName = "proxy"
                        }
                        activeControllerPort = settings.controllerPort
                        activeEnableTun = settings.enableTun
                        activeMixedPort = settings.mixedPort
                        lastConnectedElapsedMs = SystemClock.elapsedRealtime()
                        publishServiceSnapshot(
                            VpnServiceSnapshot(
                                state = VpnConnectionState.CONNECTED,
                                activeProfileName = profile.name,
                                mode = settings.mode,
                                connectedSinceMs = System.currentTimeMillis(),
                            ),
                        )
                        notificationHelper.updateConnected(
                            profileName = profile.name,
                            mode = settings.mode,
                            enableTun = settings.enableTun,
                            mixedPort = settings.mixedPort,
                        )
                        if (isScreenInteractive && !isDeviceIdle && trafficSubscribers.isNotEmpty()) {
                            trafficMonitor.open()
                        }
                        QzyriumTileService.requestTileSync(applicationContext)
                        appendLog("info", "VPN core recovered (attempt $attemptNum/$maxAttempts)", "app")
                        synchronized(recoveryLock) {
                            if (crashRecoveryJob === coroutineContext[Job]) {
                                crashRecoveryJob = null
                            }
                        }
                        recovered = true
                    } else {
                        val err = restartResult.exceptionOrNull()
                        if (err is CancellationException) throw err
                        val reason = err?.message ?: "Core failed to restart"
                        val isPermanentBinaryError = reason.contains("not found or not executable", ignoreCase = true)
                        if (isPermanentBinaryError || crashRetryCount >= CRASH_RETRY_BACKOFF_MS.size) {
                            failAndStopLocked(
                                "VPN core exited unexpectedly (code $initialCode): $reason",
                                settings,
                                profile.name,
                                expectedGen,
                            )
                            restartFinishedPermanently = true
                        } else {
                            appendLog(
                                "warning",
                                "VPN core restart attempt $attemptNum/$maxAttempts failed: $reason",
                                "app",
                            )
                        }
                    }
                }
                if (recovered || restartFinishedPermanently) return
            }
        } catch (e: CancellationException) {
            kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) {
                lifecycleMutex.withLock {
                    if (isStopping.get() || isDestroyed.get()) {
                        teardownMediaLocked()
                        processManager.stopImmediate()
                    }
                }
            }
            throw e
        } finally {
            synchronized(recoveryLock) {
                if (crashRecoveryJob === coroutineContext[Job]) {
                    crashRecoveryJob = null
                }
            }
        }
    }

    private fun failAndStopLocked(message: String, settings: AppSettings, profileName: String, expectedGen: Long) {
        appendLog("error", message, "app")
        teardownMediaLocked()
        publishServiceSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.ERROR,
                activeProfileName = profileName,
                mode = settings.mode,
                errorMessage = message,
            ),
        )
        QzyriumTileService.requestTileSync(applicationContext)
        if (transitionGen.get() == expectedGen) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(latestStartId)
        }
    }

    private fun establishTunInterfaceLocked(
        settings: AppSettings,
        excludeSelf: Boolean = true,
    ): ParcelFileDescriptor? {
        return runCatching {
            val builder = Builder()
            VpnTunBuilder.configure(
                builder,
                packageName,
                settings,
                excludeSelf = excludeSelf,
                configureIntent = notificationHelper.openAppPendingIntent,
            )
            // Always stop HevTunBridge before replacing an existing TUN FD to avoid native use-after-close.
            HevTunBridge.stop()
            val previousInterface = vpnInterface
            if (isDestroyed.get() || isStopping.get()) {
                runCatching { previousInterface?.close() }
                vpnInterface = null
                return null
            }
            // Establish the replacement TUN interface BEFORE closing the previous one so Android
            // atomically swaps tun0 with zero unencrypted leak gap.
            val established = builder.establish()
            if (established == null) {
                runCatching { previousInterface?.close() }
                vpnInterface = null
                return null
            }
            if (isDestroyed.get() || isStopping.get()) {
                runCatching { established.close() }
                runCatching { previousInterface?.close() }
                vpnInterface = null
                return null
            }
            vpnInterface = established
            activeTunExcludeSelf = excludeSelf
            if (previousInterface != null && previousInterface !== established) {
                runCatching { previousInterface.close() }
            }
            established
        }.onFailure {
            Log.e(TAG, "TUN establish failed", it)
        }.getOrNull()
    }

    private fun teardownMediaLocked() {
        networkMonitor.unregister()
        trafficMonitor.close("Stopping VPN")
        publishTraffic(VpnTrafficSnapshot())
        notificationHelper.resetCache()
        // Stop HevTunBridge and Mihomo BEFORE closing vpnInterface and protectServer so
        // libmihomo.so releases its inherited TUN FD and completes any in-flight protect.sock
        // calls cleanly without noisy shutdown errors.
        synchronized(tunLock) {
            HevTunBridge.stop()
        }
        processManager.stop()
        synchronized(tunLock) {
            runCatching { vpnInterface?.close() }
            vpnInterface = null
            activeTunIpv6 = false
            activeTunSplitTunnelMode = SplitTunnelMode.DISABLED
            activeTunSplitTunnelPackages = emptySet()
            activeTunExcludeSelf = true
        }
        stopProtectServerLocked()
        if (::repository.isInitialized) {
            runCatching { java.io.File(repository.runDir, "config.yaml").delete() }
        }
        activeTunEngineName = ""
    }

    private fun stopTunnelLocked(stopSelfService: Boolean, expectedGen: Long, stopStartId: Int) {
        teardownMediaLocked()
        if (stopSelfService && transitionGen.get() == expectedGen) {
            val cur = _snapshot.value
            if (cur.state != VpnConnectionState.DISCONNECTED) {
                publishServiceSnapshot(
                    VpnServiceSnapshot(
                        state = VpnConnectionState.DISCONNECTED,
                        activeProfileName = cur.activeProfileName,
                        mode = cur.mode,
                    ),
                )
                QzyriumTileService.requestTileSync(applicationContext)
            }
            appendLog("info", "Qzyrium VPN stopped", "app")
            stopForeground(STOP_FOREGROUND_REMOVE)
            if (stopStartId > 0) {
                stopSelf(stopStartId)
            } else {
                stopSelf()
            }
        }
    }
}
