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
    }

    private val json = Json { encodeDefaults = true }
    private val lock = Any()

    @Volatile
    private var process: Process? = null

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
            // Cap Go runtime heap & OS threads so mihomo stays compact on mobile & TV devices
            // without triggering Android LMK or waking all big CPU cores.
            val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            val lowRam = am?.isLowRamDevice == true
            env["GOGC"] = "25"
            env["GOMEMLIMIT"] = if (lowRam) "28MiB" else "40MiB"
            env["GOMAXPROCS"] = Runtime.getRuntime().availableProcessors().coerceIn(1, 2).toString()

            val spawned = synchronized(lock) {
                val p = pb.start()
                runCatching { p.outputStream.close() }
                process = p
                p
            }

            thread(isDaemon = true, name = "mihomo-stdout") {
                runCatching {
                    BufferedReader(InputStreamReader(spawned.inputStream, Charsets.UTF_8)).use { reader ->
                        var line: String? = reader.readLine()
                        while (line != null) {
                            val trimmed = line.trim()
                            if (trimmed.isNotEmpty()) {
                                val lvl = when {
                                    trimmed.contains("level=error", ignoreCase = true) -> "error"
                                    trimmed.contains("level=warning", ignoreCase = true) -> "warning"
                                    trimmed.contains("level=debug", ignoreCase = true) -> "debug"
                                    else -> "info"
                                }
                                onLogLine(lvl, trimmed)
                            }
                            line = reader.readLine()
                        }
                    }
                }
                val code = runCatching { spawned.waitFor() }.getOrDefault(-1)
                val wasStillActive = synchronized(lock) {
                    if (process === spawned) {
                        process = null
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
        val current = synchronized(lock) {
            val p = process
            process = null
            p
        } ?: return
        runCatching {
            current.destroy()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                if (!current.waitFor(250, TimeUnit.MILLISECONDS) && isProcessAlive(current)) {
                    current.destroyForcibly()
                }
            } else {
                val deadline = System.currentTimeMillis() + 250L
                while (isProcessAlive(current) && System.currentTimeMillis() < deadline) {
                    Thread.sleep(25)
                }
                if (isProcessAlive(current)) {
                    current.destroy()
                }
            }
        }.onFailure {
            Log.w(TAG, "Error stopping Mihomo process: ${it.message}")
        }
    }

    /** Non-blocking stop safe for Main Thread teardown (e.g. Service.onDestroy). */
    fun stopImmediate() {
        val current = synchronized(lock) {
            val p = process
            process = null
            p
        } ?: return
        runCatching {
            current.destroy()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && isProcessAlive(current)) {
                current.destroyForcibly()
            }
        }.onFailure {
            Log.w(TAG, "Error force-stopping Mihomo process: ${it.message}")
        }
    }

    private fun installBundledGeoAssets(runDir: File) {
        val assetFiles = listOf("country.mmdb", "geoip.dat", "geosite.dat")
        for (name in assetFiles) {
            val dst = File(runDir, name)
            if (dst.exists() && dst.length() > 1024L) continue
            runCatching {
                val tmp = File.createTempFile("$name-", ".tmp", runDir)
                try {
                    context.assets.open("geo/$name").use { input ->
                        tmp.outputStream().use { out -> input.copyTo(out) }
                    }
                    if (!tmp.renameTo(dst)) {
                        tmp.copyTo(dst, overwrite = true)
                        tmp.delete()
                    }
                } catch (e: Exception) {
                    tmp.delete()
                    throw e
                }
            }.onFailure {
                Log.w(TAG, "Could not unpack bundled geo asset $name: ${it.message}")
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
