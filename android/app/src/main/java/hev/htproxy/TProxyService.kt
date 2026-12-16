package hev.htproxy

import android.util.Log

/**
 * Upstream JNI binding for `libhev-socks5-tunnel.so` (heiher/hev-socks5-tunnel v2.21+).
 * Exact package `hev.htproxy` and exact JNI signatures match prebuilt Android `.so` symbols:
 * - TProxyStartService(Ljava/lang/String;I)Z
 * - TProxyStopService()Z
 * - TProxyGetStats()[J
 * - TProxyIsRunning()Z
 */
object TProxyService {
    private const val TAG = "TProxyService"

    @Volatile
    var isAvailable: Boolean = false
        private set

    init {
        isAvailable = try {
            System.loadLibrary("hev-socks5-tunnel")
            true
        } catch (t: LinkageError) {
            Log.w(TAG, "libhev-socks5-tunnel.so unavailable (${t.javaClass.simpleName}): ${t.message}")
            false
        } catch (t: SecurityException) {
            Log.w(TAG, "libhev-socks5-tunnel.so blocked (${t.javaClass.simpleName}): ${t.message}")
            false
        }
    }

    @JvmStatic
    external fun TProxyStartService(configPath: String, fd: Int): Boolean

    @JvmStatic
    external fun TProxyStopService(): Boolean

    @JvmStatic
    external fun TProxyGetStats(): LongArray?

    @JvmStatic
    external fun TProxyIsRunning(): Boolean
}
