package com.qzyrium.vpn.core

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.util.Log
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomRuleItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Manages the bundled Mihomo core binary (`libmihomo.so` in `nativeLibraryDir`)
 * and renders active configs through `NativeCore` (Rust `qzyrium-core`).
 */
class MihomoProcessManager(private val context: Context) {

    companion object {
        private const val TAG = "MihomoProcessManager"
        private const val PID_FILE_NAME = "mihomo.pid"
        private val PID_TO_STRING_REGEX = Regex("""pid=(\d+)""")
        private val LOGFMT_REGEX = Regex("""^(?:time="[^"]+"\s+)?level=(\w+)\s+msg=("(?:[^"\\]|\\.)*"|.*)$""")

        private fun parseStdoutLineFast(trimmed: String): Pair<String, String> {
            val m = LOGFMT_REGEX.matchEntire(trimmed)
            if (m != null) {
                val lvl = when (m.groupValues[1].lowercase()) {
                    "trace", "debug" -> "debug"
                    "warn", "warning" -> "warning"
                    "fatal", "panic", "error" -> "error"
                    else -> "info"
                }
                val rawMsg = m.groupValues[2]
                val msg = if (rawMsg.length >= 2 && rawMsg.startsWith("\"") && rawMsg.endsWith("\"")) {
                    rawMsg.substring(1, rawMsg.length - 1).replace("\\\"", "\"").replace("\\\\", "\\")
                } else {
                    rawMsg
                }
                return lvl to msg
            }
            val lvl = when {
                trimmed.contains("level=error", ignoreCase = true) -> "error"
                trimmed.contains("level=warning", ignoreCase = true) || trimmed.contains("level=warn", ignoreCase = true) -> "warning"
                trimmed.contains("level=debug", ignoreCase = true) -> "debug"
                else -> "info"
            }
            return lvl to trimmed
        }
    }

    private val json = Json { encodeDefaults = true }
    private val lock = Any()

    @Volatile
    private var process: Process? = null

    @Volatile
    private var processPid: Int? = null

    @Volatile
    private var pidFileRef: File? = null

    fun resolveCoreBinary(): File {
        val nativeDir = File(context.applicationInfo.nativeLibraryDir)
        val nativeBin = File(nativeDir, "libmihomo.so")
        if (nativeBin.exists() && nativeBin.canExecute()) return nativeBin
        val fallbackBin = File(context.filesDir, "mihomo")
        if (fallbackBin.exists() && fallbackBin.canExecute()) return fallbackBin
        return nativeBin
    }

    private fun isProcessAlive(proc: Process): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            proc.isAlive
        } else {
            try {
                proc.exitValue()
                false
            } catch (_: IllegalThreadStateException) {
                true
            }
        }
    }

    fun isRunning(): Boolean = process?.let { isProcessAlive(it) } == true

    suspend fun start(
        runDir: File,
        profileYaml: String,
        settings: AppSettings,
        customRules: List<CustomRuleItem>,
        onLogLine: (level: String, message: String) -> Unit,
        onUnexpectedExit: ((exitCode: Int) -> Unit)? = null,
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            stop()
            runDir.mkdirs()
            installBundledGeoAssets(runDir)

            val settingsJson = buildCoreSettingsJson(settings)
            val rulesJson = json.encodeToString(customRules)
            val rendered = NativeCore.safeBuildConfig(
                profileYaml = profileYaml,
                mixedPort = settings.mixedPort,
                controllerPort = settings.controllerPort,
                settingsJson = settingsJson,
                customRulesJson = rulesJson,
            )

            val configFile = File(runDir, "config.yaml")
            val tmpConfig = File.createTempFile("config-", ".yaml.tmp", runDir)
            tmpConfig.writeText(rendered, Charsets.UTF_8)
            if (!tmpConfig.renameTo(configFile)) {
                configFile.writeText(rendered, Charsets.UTF_8)
                tmpConfig.delete()
            }

            val binary = resolveCoreBinary()
            if (!binary.exists() || !binary.canExecute()) {
                error(
                    "Mihomo executable (libmihomo.so) not found or not executable in ${binary.parent}. " +
                        "Build with scripts/build-android.py.",
                )
            }

            val pidFile = File(runDir, PID_FILE_NAME)
            reapStaleProcess(pidFile, binary)

            val pb = ProcessBuilder(
                binary.absolutePath,
                "-d",
                runDir.absolutePath,
                "-f",
                configFile.absolutePath,
            )
            pb.redirectErrorStream(true)
            val env = pb.environment()
            env["SAFE_PATHS"] = runDir.absolutePath
            // Tune Go GC for mobile battery life: avoid GC thrashing from overly tight GOGC/GOMEMLIMIT
            // while still bounding heap & OS threads so Android LMK doesn't kill the :vpn process.
            val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            val lowRam = am?.isLowRamDevice == true
            env["GOGC"] = if (lowRam) "50" else "80"
            env["GOMEMLIMIT"] = if (lowRam) "48MiB" else "96MiB"
            env["GOMAXPROCS"] = Runtime.getRuntime().availableProcessors().coerceIn(1, 2).toString()
            env["MALLOC_ARENA_MAX"] = "2"

            val spawned = synchronized(lock) {
                val p = pb.start()
                runCatching { p.outputStream.close() }
                val pid = extractPid(p)
                process = p
                processPid = pid
                pidFileRef = pidFile
                if (pid != null && pid > 1) {
                    runCatching { pidFile.writeText(pid.toString(), Charsets.UTF_8) }
                } else {
                    runCatching { pidFile.delete() }
                }
                p
            }

            thread(isDaemon = true, name = "mihomo-stdout") {
                runCatching { android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND) }
                runCatching {
                    BufferedReader(InputStreamReader(spawned.inputStream, Charsets.UTF_8)).use { reader ->
                        var line: String? = reader.readLine()
                        while (line != null) {
                            val trimmed = line.trim()
                            if (trimmed.isNotEmpty()) {
                                val (lvl, msg) = parseStdoutLineFast(trimmed)
                                if (msg.isNotBlank()) {
                                    onLogLine(lvl, msg)
                                }
                            }
                            line = reader.readLine()
                        }
                    }
                }
                val code = runCatching { spawned.waitFor() }.getOrDefault(-1)
                val wasStillActive = synchronized(lock) {
                    if (process === spawned) {
                        process = null
                        processPid = null
                        runCatching { pidFile.delete() }
                        true
                    } else {
                        false
                    }
                }
                if (wasStillActive) {
                    onUnexpectedExit?.invoke(code)
                }
            }
            Unit
        }
    }

    /** Blocking stop intended for IO/background threads. */
    fun stop() {
        val (current, pid, pidFile) = synchronized(lock) {
            val p = process
            val pPid = processPid
            val pf = pidFileRef
            process = null
            processPid = null
            Triple(p, pPid, pf)
        }
        if (current != null) {
            runCatching {
                current.destroy()
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    if (!current.waitFor(250, TimeUnit.MILLISECONDS) && isProcessAlive(current)) {
                        forceKillProcess(current, pid)
                    }
                } else {
                    val deadline = System.currentTimeMillis() + 250L
                    while (isProcessAlive(current) && System.currentTimeMillis() < deadline) {
                        Thread.sleep(25)
                    }
                    if (isProcessAlive(current)) {
                        forceKillProcess(current, pid)
                    }
                }
            }.onFailure {
                Log.w(TAG, "Error stopping Mihomo process: ${it.message}")
            }
        }
        runCatching { pidFile?.delete() }
    }

    /** Non-blocking stop safe for Main Thread teardown (e.g. Service.onDestroy). */
    fun stopImmediate() {
        val (current, pid, pidFile) = synchronized(lock) {
            val p = process
            val pPid = processPid
            val pf = pidFileRef
            process = null
            processPid = null
            Triple(p, pPid, pf)
        }
        if (current != null) {
            runCatching {
                current.destroy()
                forceKillProcess(current, pid)
            }.onFailure {
                Log.w(TAG, "Error force-stopping Mihomo process: ${it.message}")
            }
        }
        runCatching { pidFile?.delete() }
    }

    private fun forceKillProcess(proc: Process, pid: Int?) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            runCatching { proc.destroyForcibly() }
        } else {
            runCatching { proc.destroy() }
        }
        if (pid != null && pid > 1 && isProcessAlive(proc)) {
            runCatching { android.os.Process.sendSignal(pid, 9) } // SIGKILL fallback for API 24-25
        }
    }

    private fun extractPid(proc: Process): Int? {
        runCatching {
            val pidMethod = Process::class.java.getMethod("pid")
            val v = (pidMethod.invoke(proc) as? Number)?.toInt()
            if (v != null && v > 1) return v
        }
        runCatching {
            var cls: Class<*>? = proc.javaClass
            while (cls != null) {
                val field = cls.declaredFields.firstOrNull { it.name == "pid" }
                if (field != null) {
                    field.isAccessible = true
                    val v = (field.get(proc) as? Number)?.toInt()
                    if (v != null && v > 1) return v
                }
                cls = cls.superclass
            }
        }
        return PID_TO_STRING_REGEX.find(proc.toString())?.groupValues?.getOrNull(1)?.toIntOrNull()
            ?.takeIf { it > 1 }
    }

    private fun reapStaleProcess(pidFile: File, binary: File) {
        if (!pidFile.exists()) return
        val stalePid = runCatching { pidFile.readText(Charsets.UTF_8).trim().toIntOrNull() }.getOrNull()
        runCatching { pidFile.delete() }
        if (stalePid == null || stalePid <= 1 || stalePid == android.os.Process.myPid()) return

        val procDir = File("/proc/$stalePid")
        if (!procDir.exists()) return

        // Verify UID and binary name in /proc/<pid> before signaling so we never signal an unrelated PID.
        val myUid = android.os.Process.myUid()
        val uidMatches = runCatching {
            val statusText = File(procDir, "status").readText(Charsets.UTF_8)
            val uidLine = statusText.lineSequence().firstOrNull { it.startsWith("Uid:") } ?: return@runCatching false
            val realUid = uidLine.removePrefix("Uid:").trim().split(Regex("\\s+")).firstOrNull()?.toIntOrNull()
            realUid == myUid
        }.getOrDefault(false)
        if (!uidMatches) return

        val cmdlineMatches = runCatching {
            val cmdline = File(procDir, "cmdline").readBytes().toString(Charsets.UTF_8)
            cmdline.contains("libmihomo.so") || cmdline.contains(binary.name)
        }.getOrDefault(false)
        if (!cmdlineMatches) return

        Log.w(TAG, "Reaping stale Mihomo process pid=$stalePid")
        runCatching { android.os.Process.sendSignal(stalePid, 15) } // SIGTERM
        val deadline = System.currentTimeMillis() + 200L
        while (procDir.exists() && System.currentTimeMillis() < deadline) {
            runCatching { Thread.sleep(25) }
        }
        if (procDir.exists()) {
            runCatching { android.os.Process.sendSignal(stalePid, 9) } // SIGKILL
        }
    }

    private fun installBundledGeoAssets(runDir: File) {
        // Android filesystems are case-sensitive and Mihomo opens `Country.mmdb` (capital C)
        // while some helper paths read `country.mmdb`, so mirror both names like Desktop Linux.
        val assetTargets = listOf(
            "country.mmdb" to listOf("Country.mmdb", "country.mmdb"),
            "geoip.dat" to listOf("geoip.dat"),
            "geosite.dat" to listOf("geosite.dat"),
        )
        for ((assetName, dstNames) in assetTargets) {
            val missing = dstNames.map { File(runDir, it) }.filter { !it.exists() || it.length() <= 1024L }
            if (missing.isEmpty()) continue
            runCatching {
                val primary = missing.first()
                val tmp = File.createTempFile("$assetName-", ".tmp", runDir)
                try {
                    context.assets.open("geo/$assetName").use { input ->
                        tmp.outputStream().use { out -> input.copyTo(out) }
                    }
                    if (!tmp.renameTo(primary)) {
                        tmp.copyTo(primary, overwrite = true)
                        tmp.delete()
                    }
                } catch (e: Exception) {
                    tmp.delete()
                    throw e
                }
                for (mirror in missing.drop(1)) {
                    val mirrorTmp = File.createTempFile("${mirror.name}-", ".tmp", runDir)
                    try {
                        primary.copyTo(mirrorTmp, overwrite = true)
                        if (!mirrorTmp.renameTo(mirror)) {
                            mirrorTmp.copyTo(mirror, overwrite = true)
                            mirrorTmp.delete()
                        }
                    } catch (e: Exception) {
                        mirrorTmp.delete()
                        throw e
                    }
                }
            }.onFailure {
                Log.w(TAG, "Could not unpack bundled geo asset $assetName: ${it.message}")
            }
        }
    }

    private fun buildCoreSettingsJson(settings: AppSettings): String {
        val obj = buildJsonObject {
            putJsonObject("general") {
                put("language", settings.language)
                put("userAgent", settings.userAgent)
            }
            putJsonObject("kernel") {
                put("mode", settings.mode.wireValue)
                put("mixedPort", settings.mixedPort)
                put("controllerPort", settings.controllerPort)
                put("controllerSecret", NetworkClients.sessionControllerSecret)
                put("allowLan", settings.allowLan)
                put("ipv6", settings.ipv6)
                put("logLevel", "warning")
                put("mobilePowerSave", true)
                // On non-root Android, VpnService + HevTunBridge owns the TUN interface and forwards
                // all TCP/UDP/DNS traffic into Mihomo's local mixed-port.
                putJsonObject("tun") {
                    put("enable", false)
                    put("stack", "gvisor")
                    put("autoRoute", false)
                    put("strictRoute", false)
                    put("mtu", 8500)
                    put("ipv6", settings.ipv6)
                }
                if (settings.dnsOverrideEnabled) {
                    putJsonObject("dns") {
                        put("enable", true)
                        put("listen", "127.0.0.1:1053")
                        put("enhanced-mode", if (settings.dnsFakeIp) "fake-ip" else "redir-host")
                        put("ipv6", settings.ipv6)
                        putJsonArray("default-nameserver") {
                            add("1.1.1.1")
                            add("8.8.8.8")
                        }
                        putJsonArray("nameserver") {
                            add("https://cloudflare-dns.com/dns-query")
                            add("https://dns.google/dns-query")
                        }
                        putJsonArray("proxy-server-nameserver") {
                            add("1.1.1.1")
                            add("8.8.8.8")
                        }
                    }
                }
                if (settings.snifferOverrideEnabled) {
                    putJsonObject("sniffer") {
                        put("enable", settings.snifferEnabled)
                        put("parse-pure-ip", true)
                        put("override-destination", true)
                        putJsonObject("sniff") {
                            putJsonObject("HTTP") {
                                putJsonArray("ports") {
                                    add(80)
                                    add("8080-8880")
                                }
                                put("override-destination", true)
                            }
                            putJsonObject("TLS") {
                                putJsonArray("ports") {
                                    add(443)
                                    add(8443)
                                }
                            }
                            putJsonObject("QUIC") {
                                putJsonArray("ports") {
                                    add(443)
                                    add(8443)
                                }
                            }
                        }
                    }
                }
            }
        }
        return obj.toString()
    }
}
