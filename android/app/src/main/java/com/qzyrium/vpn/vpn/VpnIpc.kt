package com.qzyrium.vpn.vpn

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.Bundle
import android.os.DeadObjectException
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Message
import android.os.Messenger
import android.util.Log
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.TrafficSample
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.data.VpnTrafficSnapshot
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

/**
 * Cross-process Binder Messenger IPC protocol between the main UI process (`MainActivity`)
 * and the lightweight isolated `:vpn` process (`QzyriumVpnService`).
 */
object VpnIpcContract {
    const val ACTION_BIND_IPC = "com.qzyrium.vpn.action.BIND_IPC"

    // Client (UI process) -> Service (:vpn process)
    const val MSG_REGISTER_CLIENT = 1
    const val MSG_UNREGISTER_CLIENT = 2
    const val MSG_SET_LOGS_SUBSCRIBED = 3
    const val MSG_CLEAR_LOGS = 4
    const val MSG_UPDATE_MODE = 5
    const val MSG_SET_TRAFFIC_SUBSCRIBED = 6

    // Service (:vpn process) -> Client (UI process)
    const val MSG_SNAPSHOT = 10
    const val MSG_TRAFFIC = 11
    const val MSG_LOGS_SNAPSHOT = 12
    const val MSG_LOG_ENTRY = 13

    // Snapshot bundle keys
    const val KEY_STATE = "state"
    const val KEY_PROFILE_NAME = "profile_name"
    const val KEY_MODE = "mode"
    const val KEY_CONNECTED_SINCE = "connected_since"
    const val KEY_ERROR_MSG = "error_msg"
    const val KEY_CONTROLLER_PORT = "ctrl_port"
    const val KEY_CONTROLLER_SECRET = "ctrl_secret"
    const val KEY_DIAG_CORE_STARTS = "diag_core_starts"
    const val KEY_DIAG_READINESS_PROBES = "diag_readiness_probes"
    const val KEY_DIAG_RELOADS = "diag_reloads"
    const val KEY_DIAG_MONITOR_ACTIVE_MS = "diag_monitor_active_ms"
    const val KEY_DIAG_TUN_ENGINE = "diag_tun_engine"

    // Traffic bundle keys
    const val KEY_UP = "up"
    const val KEY_DOWN = "down"
    const val KEY_SESSION_DL = "session_dl"
    const val KEY_SESSION_UL = "session_ul"

    // Logs bundle keys
    const val KEY_LOGS_JSON = "logs_json"
    const val KEY_LOG_ID = "log_id"
    const val KEY_LOG_LEVEL = "log_level"
    const val KEY_LOG_PAYLOAD = "log_payload"
    const val KEY_LOG_SOURCE = "log_source"
    const val KEY_LOG_TIME = "log_time"

    const val MAX_CLIENT_LOGS = AppConstants.MAX_LOG_RING_ENTRIES
    private const val MAX_LOGS_JSON_BYTES = 128 * 1024

    val json: Json get() = JsonFormats.Default

    fun snapshotToBundle(
        snap: VpnServiceSnapshot,
        controllerPort: Int,
        controllerSecret: String,
    ): Bundle = Bundle(12).apply {
        putString(KEY_STATE, snap.state.name)
        putString(KEY_PROFILE_NAME, snap.activeProfileName)
        putString(KEY_MODE, snap.mode.wireValue)
        putLong(KEY_CONNECTED_SINCE, snap.connectedSinceMs ?: -1L)
        if (snap.errorMessage != null) putString(KEY_ERROR_MSG, snap.errorMessage)
        putInt(KEY_CONTROLLER_PORT, controllerPort)
        putString(KEY_CONTROLLER_SECRET, controllerSecret)
        putLong(KEY_DIAG_CORE_STARTS, snap.diagnostics.coreStarts)
        putLong(KEY_DIAG_READINESS_PROBES, snap.diagnostics.readinessProbes)
        putLong(KEY_DIAG_RELOADS, snap.diagnostics.reloads)
        putLong(KEY_DIAG_MONITOR_ACTIVE_MS, snap.diagnostics.trafficMonitorActiveMs)
        putString(KEY_DIAG_TUN_ENGINE, snap.diagnostics.activeTunEngine)
    }

    fun bundleToSnapshot(b: Bundle): Triple<VpnServiceSnapshot, Int, String> {
        val state = runCatching {
            VpnConnectionState.valueOf(b.getString(KEY_STATE) ?: VpnConnectionState.DISCONNECTED.name)
        }.getOrDefault(VpnConnectionState.DISCONNECTED)
        val connectedSince = b.getLong(KEY_CONNECTED_SINCE, -1L).takeIf { it > 0L }
        val diagnostics = com.qzyrium.vpn.data.VpnDiagnosticsSnapshot(
            coreStarts = b.getLong(KEY_DIAG_CORE_STARTS, 0L),
            readinessProbes = b.getLong(KEY_DIAG_READINESS_PROBES, 0L),
            reloads = b.getLong(KEY_DIAG_RELOADS, 0L),
            trafficMonitorActiveMs = b.getLong(KEY_DIAG_MONITOR_ACTIVE_MS, 0L),
            activeTunEngine = b.getString(KEY_DIAG_TUN_ENGINE).orEmpty(),
        )
        val snap = VpnServiceSnapshot(
            state = state,
            activeProfileName = b.getString(KEY_PROFILE_NAME).orEmpty(),
            mode = RoutingMode.fromWire(b.getString(KEY_MODE)),
            connectedSinceMs = connectedSince,
            errorMessage = b.getString(KEY_ERROR_MSG),
            diagnostics = diagnostics,
        )
        val port = b.getInt(KEY_CONTROLLER_PORT, AppConstants.DEFAULT_CONTROLLER_PORT)
        val secret = b.getString(KEY_CONTROLLER_SECRET).orEmpty()
        return Triple(snap, port, secret)
    }

    fun trafficToBundle(t: VpnTrafficSnapshot): Bundle = Bundle(4).apply {
        putLong(KEY_UP, t.up)
        putLong(KEY_DOWN, t.down)
        putLong(KEY_SESSION_DL, t.sessionDownload)
        putLong(KEY_SESSION_UL, t.sessionUpload)
    }

    fun bundleToTraffic(b: Bundle): VpnTrafficSnapshot = VpnTrafficSnapshot(
        up = b.getLong(KEY_UP, 0L),
        down = b.getLong(KEY_DOWN, 0L),
        sessionDownload = b.getLong(KEY_SESSION_DL, 0L),
        sessionUpload = b.getLong(KEY_SESSION_UL, 0L),
    )

    fun logEntryToBundle(entry: LogEntry): Bundle = Bundle(5).apply {
        putLong(KEY_LOG_ID, entry.id)
        putString(KEY_LOG_LEVEL, entry.level)
        putString(KEY_LOG_PAYLOAD, entry.payload)
        putString(KEY_LOG_SOURCE, entry.source)
        putString(KEY_LOG_TIME, entry.time)
    }

    fun bundleToLogEntry(b: Bundle): LogEntry = LogEntry(
        id = b.getLong(KEY_LOG_ID, 0L),
        level = b.getString(KEY_LOG_LEVEL) ?: "info",
        payload = b.getString(KEY_LOG_PAYLOAD).orEmpty(),
        source = b.getString(KEY_LOG_SOURCE) ?: "app",
        time = b.getString(KEY_LOG_TIME).orEmpty(),
    )

    fun logsSnapshotToBundle(entries: List<LogEntry>): Bundle {
        var slice = entries
        var encoded = json.encodeToString(slice)
        // Guard against Binder TransactionTooLargeException on unusually verbose log bursts.
        while (encoded.toByteArray(Charsets.UTF_8).size > MAX_LOGS_JSON_BYTES && slice.size > 16) {
            slice = slice.drop(slice.size / 2)
            encoded = json.encodeToString(slice)
        }
        return Bundle(1).apply {
            putString(KEY_LOGS_JSON, encoded)
        }
    }

    fun bundleToLogsSnapshot(b: Bundle): List<LogEntry> {
        val raw = b.getString(KEY_LOGS_JSON) ?: return emptyList()
        return runCatching { json.decodeFromString<List<LogEntry>>(raw) }.getOrDefault(emptyList())
    }
}

/**
 * UI-process IPC client bridging live state, traffic, controller credentials, and on-demand logs
 * from the isolated `:vpn` process.
 *
 * Uses passive binding (`flags = 0`) so opening the UI while VPN is disconnected never spawns
 * an unnecessary `:vpn` process, while immediately connecting the moment VPN starts or if VPN
 * is already running in the background. Unbinds cleanly on `MainActivity.onStop()` so Android
 * can freely reclaim the UI process while `:vpn` keeps running.
 */
object VpnIpcClient {
    private const val TAG = "VpnIpcClient"
    const val TRAFFIC_HISTORY_CAPACITY = 60

    private val _snapshot = MutableStateFlow(VpnServiceSnapshot())
    val snapshot: StateFlow<VpnServiceSnapshot> = _snapshot.asStateFlow()

    private val _traffic = MutableStateFlow(VpnTrafficSnapshot())
    val traffic: StateFlow<VpnTrafficSnapshot> = _traffic.asStateFlow()

    private val trafficRing = ArrayDeque<TrafficSample>(TRAFFIC_HISTORY_CAPACITY)
    private val _trafficHistory = MutableStateFlow<List<TrafficSample>>(emptyList())
    val trafficHistory: StateFlow<List<TrafficSample>> = _trafficHistory.asStateFlow()

    private val _logs = MutableStateFlow<List<LogEntry>>(emptyList())
    val logs: StateFlow<List<LogEntry>> = _logs.asStateFlow()

    @Volatile
    var controllerPort: Int = AppConstants.DEFAULT_CONTROLLER_PORT
        private set

    @Volatile
    var controllerSecret: String = ""
        private set

    private val lock = Any()
    private var appContext: Context? = null
    private var bindRequested: Boolean = false
    private var serviceMessenger: Messenger? = null
    @Volatile
    private var wantLogs: Boolean = false
    @Volatile
    private var wantTraffic: Boolean = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private val pendingLogEntries = ArrayList<LogEntry>(32)
    private var pendingLogsFlushScheduled: Boolean = false
    private val flushLogsRunnable = Runnable {
        pendingLogsFlushScheduled = false
        flushPendingLogs()
    }
    private val staleBindResetRunnable = Runnable {
        val shouldReset = synchronized(lock) {
            serviceMessenger == null
        }
        if (shouldReset && _snapshot.value.state.isActive) {
            resetToDisconnected()
        }
    }

    private fun flushPendingLogs() {
        if (pendingLogEntries.isEmpty()) return
        if (!wantLogs) {
            pendingLogEntries.clear()
            return
        }
        val batch = ArrayList(pendingLogEntries)
        pendingLogEntries.clear()
        _logs.update { cur ->
            val seen = HashSet<Long>(cur.size + batch.size)
            for (e in cur) seen.add(e.id)
            val appended = batch.filter { seen.add(it.id) }
            if (appended.isEmpty()) return@update cur
            val mergedSize = cur.size + appended.size
            if (mergedSize > VpnIpcContract.MAX_CLIENT_LOGS) {
                val dropCount = mergedSize - VpnIpcContract.MAX_CLIENT_LOGS
                if (dropCount >= cur.size) {
                    appended.takeLast(VpnIpcContract.MAX_CLIENT_LOGS)
                } else {
                    cur.drop(dropCount) + appended
                }
            } else {
                cur + appended
            }
        }
    }

    private fun clearPendingLogsOnMain() {
        mainHandler.post {
            mainHandler.removeCallbacks(flushLogsRunnable)
            pendingLogsFlushScheduled = false
            pendingLogEntries.clear()
        }
    }

    private val incomingHandler = Handler(Looper.getMainLooper()) { msg ->
        when (msg.what) {
            VpnIpcContract.MSG_SNAPSHOT -> {
                val data = msg.data ?: return@Handler true
                val (snap, port, secret) = VpnIpcContract.bundleToSnapshot(data)
                if (port in 1024..65535) controllerPort = port
                if (secret.isNotBlank()) controllerSecret = secret
                _snapshot.value = snap
                if (snap.state != VpnConnectionState.CONNECTED) {
                    _traffic.value = VpnTrafficSnapshot()
                    trafficRing.clear()
                    _trafficHistory.value = emptyList()
                }
                true
            }
            VpnIpcContract.MSG_TRAFFIC -> {
                val data = msg.data ?: return@Handler true
                val snap = VpnIpcContract.bundleToTraffic(data)
                _traffic.value = snap
                if (trafficRing.size >= TRAFFIC_HISTORY_CAPACITY) {
                    trafficRing.removeFirst()
                }
                trafficRing.addLast(TrafficSample(up = snap.up, down = snap.down))
                _trafficHistory.value = ArrayList(trafficRing)
                true
            }
            VpnIpcContract.MSG_LOGS_SNAPSHOT -> {
                val data = msg.data ?: return@Handler true
                mainHandler.removeCallbacks(flushLogsRunnable)
                pendingLogsFlushScheduled = false
                pendingLogEntries.clear()
                if (wantLogs) {
                    _logs.value = VpnIpcContract.bundleToLogsSnapshot(data).distinctBy { it.id }
                }
                true
            }
            VpnIpcContract.MSG_LOG_ENTRY -> {
                val data = msg.data ?: return@Handler true
                if (wantLogs) {
                    pendingLogEntries.add(VpnIpcContract.bundleToLogEntry(data))
                    if (pendingLogEntries.size > VpnIpcContract.MAX_CLIENT_LOGS) {
                        val excess = pendingLogEntries.size - VpnIpcContract.MAX_CLIENT_LOGS
                        pendingLogEntries.subList(0, excess).clear()
                    }
                    if (!pendingLogsFlushScheduled) {
                        pendingLogsFlushScheduled = true
                        mainHandler.postDelayed(flushLogsRunnable, 150L)
                    }
                }
                true
            }
            else -> false
        }
    }

    private val replyMessenger = Messenger(incomingHandler)

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            mainHandler.removeCallbacks(staleBindResetRunnable)
            val remote = Messenger(service)
            val logsWanted: Boolean
            val trafficWanted: Boolean
            synchronized(lock) {
                if (!bindRequested) {
                    // Unbound before connection completed; do not register.
                    return
                }
                serviceMessenger = remote
                logsWanted = wantLogs
                trafficWanted = wantTraffic
            }
            sendRegister(remote, logsWanted, trafficWanted)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            synchronized(lock) {
                serviceMessenger = null
            }
            resetToDisconnected()
        }

        override fun onBindingDied(name: ComponentName?) {
            val ctxToRebind: Context?
            synchronized(lock) {
                serviceMessenger = null
                ctxToRebind = if (bindRequested) appContext else null
                if (bindRequested && appContext != null) {
                    runCatching { appContext?.unbindService(this) }
                    bindRequested = false
                }
            }
            resetToDisconnected()
            // Re-register passive bind so the next VPN start reconnects automatically.
            if (ctxToRebind != null) {
                bind(ctxToRebind)
            }
        }
    }

    fun bind(context: Context, forceRebindIfNotConnected: Boolean = false) {
        val ctx = context.applicationContext
        synchronized(lock) {
            appContext = ctx
            if (serviceMessenger != null) return
            if (bindRequested) {
                if (!forceRebindIfNotConnected) return
                runCatching { ctx.unbindService(connection) }
                bindRequested = false
            }
            val intent = Intent(ctx, QzyriumVpnService::class.java).setAction(VpnIpcContract.ACTION_BIND_IPC)
            val ok = runCatching {
                ctx.bindService(intent, connection, 0)
            }.onFailure {
                Log.w(TAG, "bindService failed: ${it.message}")
            }.getOrDefault(false)
            bindRequested = ok
        }
        // Passive bindService(..., 0) returns true even if :vpn stopped while app was backgrounded,
        // and never invokes onServiceConnected/onServiceDisconnected. If no binder arrives shortly,
        // clear any stale CONNECTED snapshot from before backgrounding.
        mainHandler.removeCallbacks(staleBindResetRunnable)
        if (_snapshot.value.state.isActive) {
            mainHandler.postDelayed(staleBindResetRunnable, 1000L)
        }
    }

    fun unbind(context: Context) {
        mainHandler.removeCallbacks(staleBindResetRunnable)
        val ctx = context.applicationContext
        val remote: Messenger?
        val wasBound: Boolean
        synchronized(lock) {
            remote = serviceMessenger
            serviceMessenger = null
            wasBound = bindRequested
            bindRequested = false
            wantLogs = false
            wantTraffic = false
        }
        if (remote != null) {
            sendUnregister(remote)
        }
        if (wasBound) {
            runCatching { ctx.unbindService(connection) }
        }
        clearPendingLogsOnMain()
        _logs.value = emptyList()
    }

    fun setLogsSubscribed(subscribed: Boolean) {
        val remote: Messenger?
        synchronized(lock) {
            wantLogs = subscribed
            remote = serviceMessenger
        }
        if (!subscribed) {
            clearPendingLogsOnMain()
            _logs.value = emptyList()
        }
        if (remote != null) {
            val msg = Message.obtain(null, VpnIpcContract.MSG_SET_LOGS_SUBSCRIBED, if (subscribed) 1 else 0, 0)
            msg.replyTo = replyMessenger
            sendSafe(remote, msg)
        }
    }

    fun setTrafficSubscribed(enabled: Boolean) {
        val remote: Messenger?
        synchronized(lock) {
            wantTraffic = enabled
            remote = serviceMessenger
        }
        if (remote != null) {
            val msg = Message.obtain(null, VpnIpcContract.MSG_SET_TRAFFIC_SUBSCRIBED, if (enabled) 1 else 0, 0)
            msg.replyTo = replyMessenger
            sendSafe(remote, msg)
        }
    }

    fun clearLogs() {
        clearPendingLogsOnMain()
        _logs.value = emptyList()
        val remote = synchronized(lock) { serviceMessenger } ?: return
        val msg = Message.obtain(null, VpnIpcContract.MSG_CLEAR_LOGS)
        sendSafe(remote, msg)
    }

    fun notifyModeChanged(mode: RoutingMode) {
        val remote = synchronized(lock) { serviceMessenger } ?: return
        val msg = Message.obtain(null, VpnIpcContract.MSG_UPDATE_MODE).apply {
            data = Bundle(1).apply {
                putString(VpnIpcContract.KEY_MODE, mode.wireValue)
            }
        }
        sendSafe(remote, msg)
    }

    fun markDisconnectedLocally() {
        resetToDisconnected()
    }

    private fun resetToDisconnected() {
        _traffic.value = VpnTrafficSnapshot()
        mainHandler.post {
            trafficRing.clear()
            _trafficHistory.value = emptyList()
        }
        _snapshot.update { cur ->
            if (cur.state.isActive) {
                VpnServiceSnapshot(
                    state = VpnConnectionState.DISCONNECTED,
                    activeProfileName = cur.activeProfileName,
                    mode = cur.mode,
                )
            } else {
                cur
            }
        }
    }

    private fun sendRegister(remote: Messenger, logsWanted: Boolean, trafficWanted: Boolean) {
        val msg = Message.obtain(
            null,
            VpnIpcContract.MSG_REGISTER_CLIENT,
            if (logsWanted) 1 else 0,
            if (trafficWanted) 1 else 0,
        )
        msg.replyTo = replyMessenger
        sendSafe(remote, msg)
    }

    private fun sendUnregister(remote: Messenger) {
        val msg = Message.obtain(null, VpnIpcContract.MSG_UNREGISTER_CLIENT)
        msg.replyTo = replyMessenger
        sendSafe(remote, msg)
    }

    private fun sendSafe(remote: Messenger, msg: Message) {
        try {
            remote.send(msg)
        } catch (_: DeadObjectException) {
            synchronized(lock) {
                if (serviceMessenger === remote) serviceMessenger = null
            }
        } catch (e: Exception) {
            Log.w(TAG, "IPC send failed: ${e.message}")
        }
    }
}
