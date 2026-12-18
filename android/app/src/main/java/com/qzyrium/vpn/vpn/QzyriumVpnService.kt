package com.qzyrium.vpn.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.IpPrefix
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.VpnService
import android.os.Build
import java.net.InetAddress
import android.os.DeadObjectException
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.os.ParcelFileDescriptor
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.MihomoApiClient
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.TrafficSample
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.data.VpnTrafficSnapshot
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
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import okhttp3.WebSocket
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.atomic.AtomicLong

/**
 * Android VpnService hosting the TUN interface, per-app Split Tunneling,
 * Mihomo core lifecycle, foreground notification, and live traffic/log StateFlows.
 */
class QzyriumVpnService : VpnService() {

    companion object {
        private const val TAG = "QzyriumVpnService"
        private const val CHANNEL_ID = "qzyrium_vpn_status"
        private const val NOTIFICATION_ID = 1042

        const val ACTION_START = "com.qzyrium.vpn.action.START"
        const val ACTION_STOP = "com.qzyrium.vpn.action.STOP"
        const val ACTION_RELOAD = "com.qzyrium.vpn.action.RELOAD"

        private val _snapshot = MutableStateFlow(VpnServiceSnapshot())
        val snapshot: StateFlow<VpnServiceSnapshot> = _snapshot.asStateFlow()

        private val _traffic = MutableStateFlow(VpnTrafficSnapshot())
        val traffic: StateFlow<VpnTrafficSnapshot> = _traffic.asStateFlow()

        private const val MAX_LOG_ENTRIES = 250
        private val logLock = Any()
        private val logRing = ArrayDeque<LogEntry>(MAX_LOG_ENTRIES)
        private val logSeq = AtomicLong(1L)
        private val timeFormatLocal = object : ThreadLocal<SimpleDateFormat>() {
            override fun initialValue(): SimpleDateFormat = SimpleDateFormat("HH:mm:ss", Locale.US)
        }

        @Volatile
        private var activeControllerPort: Int = 9095

        private val ipcClients = CopyOnWriteArraySet<Messenger>()
        private val logSubscribers = CopyOnWriteArraySet<Messenger>()

        private fun sendIpcMessage(client: Messenger, what: Int, bundle: android.os.Bundle? = null) {
            try {
                val msg = Message.obtain(null, what)
                if (bundle != null) msg.data = bundle
                client.send(msg)
            } catch (_: DeadObjectException) {
                ipcClients.remove(client)
                logSubscribers.remove(client)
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
            if (ipcClients.isEmpty()) return
            val bundle = VpnIpcContract.trafficToBundle(t)
            for (client in ipcClients) {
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
            val timestamp = timeFormatLocal.get()?.format(Date()).orEmpty()
            val entry = LogEntry(
                id = logSeq.getAndIncrement(),
                level = level,
                payload = payload,
                source = source,
                time = timestamp,
            )
            synchronized(logLock) {
                if (logRing.size >= MAX_LOG_ENTRIES) {
                    logRing.removeFirst()
                }
                logRing.addLast(entry)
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
                VpnIpcClient.markDisconnectedLocally()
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

        fun reloadVpn(context: Context) {
            val intent = Intent(context, QzyriumVpnService::class.java).setAction(ACTION_RELOAD)
            runCatching { context.startService(intent) }
                .onFailure { Log.w(TAG, "Reload VPN skipped: ${it.message}") }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lifecycleMutex = Mutex()
    private lateinit var repository: AppRepository
    private lateinit var processManager: MihomoProcessManager
    private lateinit var apiClient: MihomoApiClient

    private lateinit var openAppPendingIntent: PendingIntent
    private lateinit var stopVpnPendingIntent: PendingIntent

    @Volatile
    private var vpnInterface: ParcelFileDescriptor? = null

    private val trafficSocketLock = Any()

    @Volatile
    private var trafficSocket: WebSocket? = null

    @Volatile
    private var trafficSyncJob: Job? = null

    @Volatile
    private var trafficReconnectJob: Job? = null

    @Volatile
    private var activeEnableTun: Boolean = true

    @Volatile
    private var activeMixedPort: Int = 7895

    private val transitionGen = AtomicLong(0L)

    @Volatile
    private var latestStartId: Int = 0

    @Volatile
    private var lastNotificationTitle: String = ""

    @Volatile
    private var lastNotificationDetail: String = ""

    @Volatile
    private var isScreenInteractive: Boolean = true

    private var screenReceiverRegistered: Boolean = false
    private var networkCallbackRegistered: Boolean = false

    private val networkLock = Any()
    private val availableUnderlyingNetworks = LinkedHashMap<Network, NetworkCapabilities>()

    @Volatile
    private var lastUnderlyingNetwork: Network? = null

    @Volatile
    private var lastActiveNonNullNetwork: Network? = null

    private fun networkPriority(caps: NetworkCapabilities): Int {
        val validatedBonus = if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) 100 else 0
        val transportScore = when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> 30
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> 20
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> 10
            else -> 1
        }
        return validatedBonus + transportScore
    }

    private fun selectBestUnderlyingNetwork(closeStaleOnSwitch: Boolean) {
        val best = synchronized(networkLock) {
            availableUnderlyingNetworks.entries
                .maxByOrNull { networkPriority(it.value) }
                ?.key
        }
        val prev = lastUnderlyingNetwork
        val prevNonNull = lastActiveNonNullNetwork
        if (best == prev) return
        lastUnderlyingNetwork = best
        if (best != null) {
            lastActiveNonNullNetwork = best
        }
        runCatching {
            setUnderlyingNetworks(if (best != null) arrayOf(best) else null)
        }
        // Close stale sockets both on direct Wi-Fi <-> 5G handoff AND when recovering from an offline gap (prev == null).
        val switchedOrRecovered = best != null && (prevNonNull != null && (prev == null || prevNonNull != best))
        if (closeStaleOnSwitch && switchedOrRecovered && _snapshot.value.state == VpnConnectionState.CONNECTED) {
            scope.launch {
                apiClient.closeAllConnections()
            }
        }
    }

    private val underlyingNetworkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            val cm = getSystemService(ConnectivityManager::class.java)
            val caps = cm?.getNetworkCapabilities(network) ?: return
            if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) return
            synchronized(networkLock) {
                availableUnderlyingNetworks[network] = caps
            }
            selectBestUnderlyingNetwork(closeStaleOnSwitch = true)
        }

        override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
            if (!networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) ||
                !networkCapabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            ) {
                val removed = synchronized(networkLock) {
                    availableUnderlyingNetworks.remove(network) != null
                }
                if (removed) {
                    selectBestUnderlyingNetwork(closeStaleOnSwitch = true)
                }
                return
            }
            synchronized(networkLock) {
                availableUnderlyingNetworks[network] = networkCapabilities
            }
            selectBestUnderlyingNetwork(closeStaleOnSwitch = true)
        }

        override fun onLost(network: Network) {
            val removed = synchronized(networkLock) {
                availableUnderlyingNetworks.remove(network) != null
            }
            if (removed) {
                selectBestUnderlyingNetwork(closeStaleOnSwitch = true)
            }
        }
    }

    private fun registerUnderlyingNetworkMonitor() {
        if (networkCallbackRegistered) return
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .addCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .build()
        runCatching {
            cm.registerNetworkCallback(req, underlyingNetworkCallback)
            networkCallbackRegistered = true
            val active = cm.activeNetwork
            val caps = active?.let { cm.getNetworkCapabilities(it) }
            if (active != null && caps != null && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)) {
                synchronized(networkLock) {
                    availableUnderlyingNetworks[active] = caps
                }
            }
            selectBestUnderlyingNetwork(closeStaleOnSwitch = false)
        }
    }

    private fun unregisterUnderlyingNetworkMonitor() {
        if (!networkCallbackRegistered) return
        val cm = getSystemService(ConnectivityManager::class.java)
        runCatching { cm?.unregisterNetworkCallback(underlyingNetworkCallback) }
        networkCallbackRegistered = false
        synchronized(networkLock) {
            availableUnderlyingNetworks.clear()
        }
        lastUnderlyingNetwork = null
        lastActiveNonNullNetwork = null
        runCatching { setUnderlyingNetworks(null) }
    }

    private val screenStateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                Intent.ACTION_SCREEN_OFF -> {
                    isScreenInteractive = false
                    // Stop 1s WebSocket & evict idle loopback sockets while the screen is asleep.
                    closeTrafficSocket("Screen off")
                    scope.launch {
                        apiClient.evictIdleConnections()
                        runCatching { NetworkClients.sharedHttpClient.connectionPool.evictAll() }
                    }
                }
                Intent.ACTION_SCREEN_ON -> {
                    isScreenInteractive = true
                    if (ipcClients.isNotEmpty() && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning()) {
                        syncTotalsAndOpenTrafficSocket()
                    }
                }
                PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED -> {
                    val pm = getSystemService(PowerManager::class.java)
                    if (pm?.isDeviceIdleMode == true) {
                        closeTrafficSocket("Device entered Doze")
                        scope.launch {
                            apiClient.evictIdleConnections()
                            runCatching { NetworkClients.sharedHttpClient.connectionPool.evictAll() }
                        }
                    }
                }
            }
        }
    }

    @Volatile
    private var activeTransitionJob: Job? = null

    override fun onCreate() {
        super.onCreate()
        repository = AppRepository(applicationContext)
        processManager = MihomoProcessManager(applicationContext)
        apiClient = MihomoApiClient()
        isScreenInteractive = (getSystemService(PowerManager::class.java)?.isInteractive) != false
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
        openAppPendingIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        stopVpnPendingIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, QzyriumVpnService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        createNotificationChannel()
    }

    private val ipcHandler = Handler(Looper.getMainLooper()) { msg ->
        when (msg.what) {
            VpnIpcContract.MSG_REGISTER_CLIENT -> {
                val client = msg.replyTo ?: return@Handler true
                ipcClients.add(client)
                sendIpcMessage(
                    client,
                    VpnIpcContract.MSG_SNAPSHOT,
                    VpnIpcContract.snapshotToBundle(
                        snap = _snapshot.value,
                        controllerPort = activeControllerPort,
                        controllerSecret = NetworkClients.sessionControllerSecret,
                    ),
                )
                sendIpcMessage(
                    client,
                    VpnIpcContract.MSG_TRAFFIC,
                    VpnIpcContract.trafficToBundle(_traffic.value),
                )
                if (msg.arg1 == 1) {
                    logSubscribers.add(client)
                    sendIpcMessage(
                        client,
                        VpnIpcContract.MSG_LOGS_SNAPSHOT,
                        VpnIpcContract.logsSnapshotToBundle(currentLogsSnapshot()),
                    )
                }
                if (isScreenInteractive && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning() && trafficSocket == null) {
                    syncTotalsAndOpenTrafficSocket()
                }
                true
            }
            VpnIpcContract.MSG_UNREGISTER_CLIENT -> {
                val client = msg.replyTo
                if (client != null) {
                    ipcClients.remove(client)
                    logSubscribers.remove(client)
                }
                if (ipcClients.isEmpty()) {
                    // Zero background polling, WebSocket wakeups, or idle OkHttp timers when UI is hidden.
                    closeTrafficSocket("UI detached")
                    scope.launch {
                        apiClient.evictIdleConnections()
                        runCatching { NetworkClients.sharedHttpClient.connectionPool.evictAll() }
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
                    publishSnapshot(cur.copy(mode = newMode))
                    if (cur.state == VpnConnectionState.CONNECTED) {
                        val modeDetail = if (activeEnableTun) {
                            "TUN · ${newMode.wireValue.uppercase(Locale.US)}"
                        } else {
                            "Proxy :$activeMixedPort"
                        }
                        updateNotification(
                            title = "${getString(R.string.vpn_status_connected)} · ${cur.activeProfileName}",
                            detail = modeDetail,
                            force = true,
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
                val myGen = transitionGen.incrementAndGet()
                activeTransitionJob?.cancel()
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
                        stopTunnelLocked(stopSelfService = true, expectedGen = myGen, stopStartId = startId)
                    }
                }
                return START_NOT_STICKY
            }
            ACTION_RELOAD -> {
                val myGen = transitionGen.incrementAndGet()
                activeTransitionJob?.cancel()
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
                        val curState = _snapshot.value.state
                        if (curState == VpnConnectionState.CONNECTED || curState == VpnConnectionState.CONNECTING) {
                            stopTunnelLocked(stopSelfService = false, expectedGen = myGen, stopStartId = startId)
                            if (transitionGen.get() == myGen) {
                                startTunnelLocked(expectedGen = myGen)
                            }
                        } else if (transitionGen.get() == myGen) {
                            stopSelf(startId)
                        }
                    }
                }
                return START_NOT_STICKY
            }
            ACTION_START, VpnService.SERVICE_INTERFACE -> {
                val myGen = transitionGen.incrementAndGet()
                val entered = enterForeground(buildNotification(getString(R.string.vpn_status_connecting), ""))
                if (!entered) {
                    val msg = "Failed to enter foreground service state; aborting VPN startup"
                    appendLog("error", msg, "app")
                    val cur = _snapshot.value
                    publishSnapshot(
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
                activeTransitionJob?.cancel()
                activeTransitionJob = scope.launch {
                    lifecycleMutex.withLock {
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
        val myGen = transitionGen.incrementAndGet()
        activeTransitionJob?.cancel()
        // Synchronously reset state & tile before super.onRevoke() -> stopSelf() -> onDestroy() cancels scope.
        val cur = _snapshot.value
        if (cur.state != VpnConnectionState.DISCONNECTED) {
            publishTraffic(VpnTrafficSnapshot())
            publishSnapshot(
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
                stopTunnelLocked(stopSelfService = true, expectedGen = myGen, stopStartId = latestStartId)
            }
        }
        super.onRevoke()
    }

    override fun onDestroy() {
        unregisterUnderlyingNetworkMonitor()
        if (screenReceiverRegistered) {
            runCatching { unregisterReceiver(screenStateReceiver) }
            screenReceiverRegistered = false
        }
        closeTrafficSocket("Service destroyed")
        HevTunBridge.stop()
        processManager.stopImmediate()
        runCatching { vpnInterface?.close() }
        vpnInterface = null
        val cur = _snapshot.value
        if (cur.state == VpnConnectionState.CONNECTED || cur.state == VpnConnectionState.CONNECTING) {
            publishTraffic(VpnTrafficSnapshot())
            publishSnapshot(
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
        scope.cancel()
        super.onDestroy()
    }

    private fun enterForeground(notification: Notification): Boolean {
        val fgType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        return runCatching {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, fgType)
            true
        }.onFailure {
            Log.e(TAG, "startForeground failed: ${it.message}")
        }.getOrDefault(false)
    }

    private suspend fun startTunnelLocked(expectedGen: Long) {
        try {
            startTunnelBodyLocked(expectedGen)
        } catch (e: CancellationException) {
            teardownMediaLocked()
            throw e
        }
    }

    private suspend fun startTunnelBodyLocked(expectedGen: Long) {
        // Ensure any previous TUN/HevTunBridge/trafficSocket is torn down cleanly on repeated ACTION_START
        if (vpnInterface != null || processManager.isRunning() || networkCallbackRegistered) {
            teardownMediaLocked()
        }
        val settings = repository.loadSettings()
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
        publishSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.CONNECTING,
                activeProfileName = profile.name,
                mode = settings.mode,
            ),
        )
        QzyriumTileService.requestTileSync(applicationContext)
        appendLog("info", "Starting Qzyrium VPN with profile '${profile.name}'", "app")

        // Start Mihomo first so 127.0.0.1:mixedPort is accepting traffic before TUN routes activate
        val started = processManager.start(
            runDir = repository.runDir,
            profileYaml = yaml,
            settings = settings,
            customRules = profile.customRules,
            onLogLine = { lvl, line -> appendLog(lvl, line, "mihomo") },
            onUnexpectedExit = { code ->
                scope.launch {
                    lifecycleMutex.withLock {
                        val cur = _snapshot.value
                        if (cur.state == VpnConnectionState.CONNECTED && transitionGen.get() == expectedGen) {
                            val msg = "Mihomo core exited unexpectedly (code $code)"
                            appendLog("error", msg, "app")
                            teardownMediaLocked()
                            publishSnapshot(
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
                        }
                    }
                }
            },
        )

        if (started.isFailure) {
            failAndStopLocked(
                started.exceptionOrNull()?.message ?: "Core failed to start",
                settings,
                profile.name,
                expectedGen,
            )
            return
        }

        // Wait up to 8s for Clash External Controller readiness
        var ready = false
        repeat(32) {
            if (!processManager.isRunning()) return@repeat
            if (apiClient.getVersion() != null) {
                ready = true
                return@repeat
            }
            delay(250)
        }

        if (!processManager.isRunning()) {
            failAndStopLocked("Mihomo core exited during startup. Check Logs for details.", settings, profile.name, expectedGen)
            return
        }

        if (!ready) {
            appendLog("warning", "Mihomo controller did not respond in time; continuing monitor", "app")
        } else {
            for ((group, node) in settings.selectedGroupProxies) {
                if (node.isNotBlank()) {
                    apiClient.selectProxy(group, node)
                }
            }
            apiClient.setMode(settings.mode)
        }

        if (settings.enableTun) {
            val pfd = establishTunInterface(settings)
            if (pfd == null) {
                failAndStopLocked("Failed to establish Android TUN interface", settings, profile.name, expectedGen)
                return
            }
            registerUnderlyingNetworkMonitor()
            val bridged = HevTunBridge.start(
                runDir = repository.runDir,
                tunFd = pfd.fd,
                socksPort = settings.mixedPort,
                mtu = 8500,
                enableIpv6 = settings.ipv6,
            )
            if (!bridged) {
                // Never leave an unbridged default-route TUN open (it black-holes all device traffic).
                failAndStopLocked(
                    "TUN bridge (libhev-socks5-tunnel.so) failed to start. Switch to Proxy mode in Settings or rebuild APK with TUN library.",
                    settings,
                    profile.name,
                    expectedGen,
                )
                return
            }
            appendLog("info", "HevTunBridge active: TUN fd=${pfd.fd} -> 127.0.0.1:${settings.mixedPort}", "app")
        }

        publishTraffic(VpnTrafficSnapshot())
        publishSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.CONNECTED,
                activeProfileName = profile.name,
                mode = settings.mode,
                connectedSinceMs = System.currentTimeMillis(),
            ),
        )
        val modeDetail = if (settings.enableTun) {
            "TUN · ${settings.mode.wireValue.uppercase(Locale.US)}"
        } else {
            "Proxy :${settings.mixedPort}"
        }
        updateNotification(
            title = "${getString(R.string.vpn_status_connected)} · ${profile.name}",
            detail = modeDetail,
            force = true,
        )
        if (isScreenInteractive && ipcClients.isNotEmpty()) {
            openTrafficSocket()
        }
        QzyriumTileService.requestTileSync(applicationContext)
    }

    private fun failAndStopLocked(message: String, settings: AppSettings, profileName: String, expectedGen: Long) {
        appendLog("error", message, "app")
        teardownMediaLocked()
        publishSnapshot(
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

    private fun establishTunInterface(settings: AppSettings): ParcelFileDescriptor? {
        return runCatching {
            val builder = Builder()
                .setSession("Qzyrium Clash")
                .setMtu(8500)
                .addAddress("198.18.0.1", 15)
                .addDnsServer("198.18.0.2")
                .addRoute("0.0.0.0", 0)

            if (settings.ipv6) {
                builder.addAddress("fdfe:dcba:9876::1", 126)
                builder.addRoute("::", 0)
            }
            // When IPv6 is disabled, omit IPv6 address/route and do not call allowFamily(AF_INET6).
            // Android's VpnService natively blocks IPv6 with immediate ENETUNREACH (zero IPv6 leak,
            // zero AAAA queries, zero SYN retransmission storms against a TUN blackhole).

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                // Keep multicast, broadcast, and link-local discovery traffic (mDNS/SSDP/IGMP)
                // out of tun0 so LAN chatter never wakes hev-socks5-tunnel + Mihomo in the background.
                val excludeCidrs = mutableListOf(
                    "169.254.0.0" to 16,
                    "224.0.0.0" to 4,
                    "240.0.0.0" to 4,
                    "255.255.255.255" to 32,
                )
                if (settings.ipv6) {
                    excludeCidrs.add("fe80::" to 10)
                    excludeCidrs.add("ff00::" to 8)
                }
                for ((addr, prefix) in excludeCidrs) {
                    runCatching {
                        builder.excludeRoute(IpPrefix(InetAddress.getByName(addr), prefix))
                    }
                }
            }

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                // Passing false lets Android dynamically inherit the metered state from the active
                // underlying network reported via setUnderlyingNetworks() across Wi-Fi <-> 5G handoffs.
                builder.setMetered(false)
            }

            // VpnService.Builder forbids mixing addAllowedApplication and addDisallowedApplication.
            when (settings.splitTunnelMode) {
                SplitTunnelMode.PROXY_ONLY_SELECTED -> {
                    val targets = settings.splitTunnelPackages.filter { it != packageName }
                    var addedCount = 0
                    for (pkg in targets) {
                        if (runCatching { builder.addAllowedApplication(pkg) }.isSuccess) {
                            addedCount++
                        }
                    }
                    if (addedCount == 0) {
                        // No valid installed apps added -> fallback to excluding self so VPN never loops.
                        runCatching { builder.addDisallowedApplication(packageName) }
                    }
                }
                SplitTunnelMode.BYPASS_SELECTED -> {
                    runCatching { builder.addDisallowedApplication(packageName) }
                    for (pkg in settings.splitTunnelPackages) {
                        if (pkg != packageName) {
                            runCatching { builder.addDisallowedApplication(pkg) }
                        }
                    }
                }
                SplitTunnelMode.DISABLED -> {
                    runCatching { builder.addDisallowedApplication(packageName) }
                }
            }

            // Always stop HevTunBridge before closing an existing TUN FD to avoid native use-after-close.
            HevTunBridge.stop()
            runCatching { vpnInterface?.close() }
            vpnInterface = null
            builder.establish().also { vpnInterface = it }
        }.onFailure {
            Log.e(TAG, "TUN establish failed", it)
        }.getOrNull()
    }

    private fun closeTrafficSocket(reason: String) {
        val prev: WebSocket?
        synchronized(trafficSocketLock) {
            trafficSyncJob?.cancel()
            trafficSyncJob = null
            trafficReconnectJob?.cancel()
            trafficReconnectJob = null
            prev = trafficSocket
            trafficSocket = null
        }
        prev?.close(1000, reason)
    }

    private fun syncTotalsAndOpenTrafficSocket() {
        synchronized(trafficSocketLock) {
            trafficSyncJob?.cancel()
            trafficSyncJob = scope.launch {
                val totals = apiClient.getTrafficTotals()
                if (totals != null && _snapshot.value.state == VpnConnectionState.CONNECTED) {
                    val (dlTotal, ulTotal) = totals
                    val cur = _traffic.value
                    publishTraffic(
                        cur.copy(
                            sessionDownload = maxOf(cur.sessionDownload, dlTotal),
                            sessionUpload = maxOf(cur.sessionUpload, ulTotal),
                        ),
                    )
                }
                if (isActive && isScreenInteractive && ipcClients.isNotEmpty() && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning()) {
                    openTrafficSocket()
                }
            }
        }
    }

    private fun openTrafficSocket() {
        synchronized(trafficSocketLock) {
            if (!isScreenInteractive || ipcClients.isEmpty()) return
            trafficReconnectJob?.cancel()
            trafficReconnectJob = null
            val prev = trafficSocket
            trafficSocket = null
            prev?.close(1000, "Reopening")
            trafficSocket = apiClient.openTrafficStream(
                onSample = { ws: WebSocket, sample: TrafficSample ->
                    if (ws !== trafficSocket) return@openTrafficStream
                    val snap = _snapshot.value
                    if (snap.state != VpnConnectionState.CONNECTED) return@openTrafficStream
                    if (!isScreenInteractive || ipcClients.isEmpty()) {
                        closeTrafficSocket("UI backgrounded")
                        return@openTrafficStream
                    }
                    val cur = _traffic.value
                    publishTraffic(
                        VpnTrafficSnapshot(
                            up = sample.up,
                            down = sample.down,
                            sessionDownload = cur.sessionDownload + sample.down,
                            sessionUpload = cur.sessionUpload + sample.up,
                        ),
                    )
                },
                onClosed = { ws ->
                    // Ignore callbacks from superseded/closed sockets so reopening never causes a reconnect storm.
                    if (ws !== trafficSocket) return@openTrafficStream
                    if (isScreenInteractive && ipcClients.isNotEmpty() && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning()) {
                        synchronized(trafficSocketLock) {
                            trafficReconnectJob?.cancel()
                            trafficReconnectJob = scope.launch {
                                delay(2000L)
                                if (isActive && isScreenInteractive && ipcClients.isNotEmpty() && _snapshot.value.state == VpnConnectionState.CONNECTED && processManager.isRunning()) {
                                    openTrafficSocket()
                                }
                            }
                        }
                    }
                },
            )
        }
    }

    private fun teardownMediaLocked() {
        unregisterUnderlyingNetworkMonitor()
        closeTrafficSocket("Stopping VPN")
        publishTraffic(VpnTrafficSnapshot())
        lastNotificationTitle = ""
        lastNotificationDetail = ""
        HevTunBridge.stop()
        processManager.stop()
        runCatching { vpnInterface?.close() }
        vpnInterface = null
    }

    private fun stopTunnelLocked(stopSelfService: Boolean, expectedGen: Long, stopStartId: Int) {
        teardownMediaLocked()
        val cur = _snapshot.value
        publishSnapshot(
            VpnServiceSnapshot(
                state = VpnConnectionState.DISCONNECTED,
                activeProfileName = cur.activeProfileName,
                mode = cur.mode,
            ),
        )
        appendLog("info", "Qzyrium VPN stopped", "app")
        QzyriumTileService.requestTileSync(applicationContext)

        if (stopSelfService && transitionGen.get() == expectedGen) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            if (stopStartId > 0) {
                stopSelf(stopStartId)
            } else {
                stopSelf()
            }
        }
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java) ?: return
            val channel = NotificationChannel(
                CHANNEL_ID,
                getString(R.string.vpn_channel_name),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = getString(R.string.vpn_channel_desc)
                setShowBadge(false)
            }
            nm.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(title: String, detail: String): Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_vpn_tile)
            .setContentTitle(title)
            .setContentText(detail.ifBlank { getString(R.string.app_name) })
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openAppPendingIntent)
            .addAction(0, getString(R.string.action_disconnect), stopVpnPendingIntent)
            .build()
    }

    private fun updateNotification(title: String, detail: String, force: Boolean = false) {
        if (!force && title == lastNotificationTitle && detail == lastNotificationDetail) return
        lastNotificationTitle = title
        lastNotificationDetail = detail
        val nm = getSystemService(NotificationManager::class.java) ?: return
        runCatching { nm.notify(NOTIFICATION_ID, buildNotification(title, detail)) }
    }
}
