package com.qzyrium.vpn.tv

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.net.URLDecoder
import java.security.SecureRandom
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/**
 * Lightweight LAN Web Import server for Android TV.
 * Users scan the QR code displayed on TV with their phone and submit a
 * subscription URL or YAML configuration directly from their phone browser.
 * Protected by a per-session random token embedded in the QR URL.
 */
class TvWebImportServer(
    private val onImportUrl: (url: String, name: String?) -> Unit,
    private val onImportYaml: (name: String, yaml: String) -> Unit,
) {
    companion object {
        private const val MAX_HEADERS = 64
        private const val MAX_HEADER_LINE_BYTES = 4096
        private const val MAX_BODY_BYTES = 2_000_000
        private val IGNORED_IFACE_PREFIXES = listOf(
            "rmnet", "ccmni", "tun", "tap", "ppp", "p2p", "dummy", "veth", "docker", "lo",
        )
    }

    @Volatile
    private var serverSocket: ServerSocket? = null

    @Volatile
    private var workerPool: ExecutorService? = null

    @Volatile
    private var sessionToken: String = ""

    @Volatile
    var boundUrl: String? = null
        private set

    fun start(): String? {
        stop()
        val lanIp = findLanIpv4() ?: "127.0.0.1"
        val socket = runCatching { ServerSocket(0) }.getOrNull() ?: return null
        val token = generateToken()
        val pool = Executors.newFixedThreadPool(4) { r ->
            Thread(r, "qzyrium-tv-import-worker").apply { isDaemon = true }
        }

        serverSocket = socket
        workerPool = pool
        sessionToken = token
        val url = "http://$lanIp:${socket.localPort}/?token=$token"
        boundUrl = url

        thread(isDaemon = true, name = "qzyrium-tv-web-import") {
            while (!socket.isClosed) {
                val client = try {
                    socket.accept()
                } catch (_: Exception) {
                    if (socket.isClosed) break
                    continue
                }
                runCatching {
                    pool.execute { handleClient(client) }
                }.onFailure {
                    runCatching { client.close() }
                }
            }
        }
        return url
    }

    fun stop() {
        boundUrl = null
        sessionToken = ""
        runCatching { serverSocket?.close() }
        serverSocket = null
        runCatching { workerPool?.shutdownNow() }
        workerPool = null
    }

    private fun handleClient(socket: Socket) {
        runCatching {
            socket.use { sock ->
                sock.soTimeout = 5000
                val input = sock.getInputStream()
                val requestLine = readAsciiLine(input) ?: return
                val parts = requestLine.split(" ")
                val method = parts.getOrNull(0).orEmpty()
                val target = parts.getOrNull(1).orEmpty()
                val queryToken = extractQueryParam(target, "token")

                var contentLength = 0
                var headerCount = 0
                while (headerCount < MAX_HEADERS) {
                    val header = readAsciiLine(input) ?: break
                    if (header.isEmpty()) break
                    headerCount++
                    if (header.startsWith("Content-Length:", ignoreCase = true)) {
                        contentLength = header.substringAfter(":").trim().toIntOrNull() ?: 0
                    }
                }

                val expectedToken = sessionToken
                if (expectedToken.isBlank()) return

                if (method.equals("POST", ignoreCase = true)) {
                    if (contentLength !in 1..MAX_BODY_BYTES) {
                        writeHtmlResponse(sock, 413, renderFormHtml(expectedToken, "Payload is empty or exceeds 2 MB limit"))
                        return
                    }
                    val bodyBytes = readExactBytes(input, contentLength)
                    val form = parseForm(String(bodyBytes, Charsets.UTF_8))
                    val suppliedToken = form["token"] ?: queryToken
                    if (suppliedToken != expectedToken) {
                        writeHtmlResponse(sock, 403, renderFormHtml(null, "Invalid or expired import session. Re-scan the QR code on your TV."))
                        return
                    }
                    val name = form["name"]?.trim()?.takeIf { it.isNotBlank() }
                    val subUrl = form["url"]?.trim()?.takeIf { it.isNotBlank() }
                    val yaml = form["yaml"]?.trim()?.takeIf { it.isNotBlank() }

                    val ok = when {
                        subUrl != null -> {
                            onImportUrl(subUrl, name)
                            true
                        }
                        yaml != null -> {
                            onImportYaml(name ?: "TV Import", yaml)
                            true
                        }
                        else -> false
                    }
                    writeHtmlResponse(
                        sock,
                        200,
                        if (ok) renderSuccessHtml() else renderFormHtml(expectedToken, "Enter a subscription URL or YAML"),
                    )
                } else {
                    if (queryToken != expectedToken) {
                        writeHtmlResponse(sock, 403, renderFormHtml(null, "Please open this page by scanning the QR code on your TV."))
                    } else {
                        writeHtmlResponse(sock, 200, renderFormHtml(expectedToken, null))
                    }
                }
            }
        }
    }

    private fun readAsciiLine(input: InputStream): String? {
        val out = ByteArrayOutputStream(128)
        while (out.size() < MAX_HEADER_LINE_BYTES) {
            val b = input.read()
            if (b == -1) {
                return if (out.size() == 0) null else out.toString(Charsets.ISO_8859_1.name())
            }
            if (b == '\n'.code) break
            if (b != '\r'.code) out.write(b)
        }
        return out.toString(Charsets.ISO_8859_1.name())
    }

    private fun readExactBytes(input: InputStream, length: Int): ByteArray {
        val buf = ByteArray(length)
        var offset = 0
        while (offset < length) {
            val read = input.read(buf, offset, length - offset)
            if (read <= 0) break
            offset += read
        }
        return if (offset == length) buf else buf.copyOf(offset)
    }

    private fun extractQueryParam(target: String, key: String): String? {
        val qIdx = target.indexOf('?')
        if (qIdx < 0) return null
        val query = target.substring(qIdx + 1)
        for (pair in query.split('&')) {
            val kv = pair.split('=', limit = 2)
            if (kv.size == 2 && kv[0] == key) {
                return runCatching { URLDecoder.decode(kv[1], "UTF-8") }.getOrNull()
            }
        }
        return null
    }

    private fun parseForm(body: String): Map<String, String> {
        val result = mutableMapOf<String, String>()
        for (pair in body.split("&")) {
            val kv = pair.split("=", limit = 2)
            if (kv.size == 2) {
                val key = runCatching { URLDecoder.decode(kv[0], "UTF-8") }.getOrNull() ?: continue
                val value = runCatching { URLDecoder.decode(kv[1], "UTF-8") }.getOrNull() ?: continue
                result[key] = value
            }
        }
        return result
    }

    private fun writeHtmlResponse(socket: Socket, statusCode: Int, html: String) {
        val reason = when (statusCode) {
            200 -> "OK"
            403 -> "Forbidden"
            413 -> "Payload Too Large"
            else -> "Error"
        }
        val bytes = html.toByteArray(Charsets.UTF_8)
        val headers = buildString {
            append("HTTP/1.1 $statusCode $reason\r\n")
            append("Content-Type: text/html; charset=utf-8\r\n")
            append("Content-Length: ${bytes.size}\r\n")
            append("Connection: close\r\n\r\n")
        }
        val out = socket.getOutputStream()
        out.write(headers.toByteArray(Charsets.US_ASCII))
        out.write(bytes)
        out.flush()
    }

    private fun escapeHtml(raw: String): String = raw
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("\"", "&quot;")
        .replace("'", "&#39;")

    private fun generateToken(): String {
        val bytes = ByteArray(12)
        SecureRandom().nextBytes(bytes)
        return bytes.joinToString("") { "%02x".format(it) }
    }

    private fun renderFormHtml(token: String?, error: String?): String {
        val errHtml = if (error != null) "<div class='err'>${escapeHtml(error)}</div>" else ""
        val formHtml = if (token != null) {
            """
            <form method="POST" action="/">
              <input type="hidden" name="token" value="${escapeHtml(token)}" />
              <label>Profile Name (optional)</label>
              <input name="name" placeholder="My Subscription" />
              <label>Subscription URL (https://... or vless://...)</label>
              <input name="url" placeholder="https://example.com/sub" />
              <label>Or paste YAML / share links</label>
              <textarea name="yaml" rows="6" placeholder="proxies: ..."></textarea>
              <button type="submit">Send to TV</button>
            </form>
            """.trimIndent()
        } else {
            ""
        }
        return """
            <!doctype html>
            <html lang="en">
            <head>
              <meta charset="utf-8"/>
              <meta name="viewport" content="width=device-width,initial-scale=1"/>
              <title>Qzyrium TV Import</title>
              <style>
                body { margin:0; font-family: system-ui, -apple-system, sans-serif; background:#0a0a0c; color:#f4f4f8; padding:24px; }
                .card { max-width:520px; margin:0 auto; background:#121216; border:1px solid #27272f; border-radius:16px; padding:22px; }
                h1 { margin:0 0 6px; font-size:20px; color:#c4b5fd; }
                p { margin:0 0 18px; font-size:13px; color:#a1a1aa; }
                label { display:block; font-size:12px; color:#a1a1aa; margin:12px 0 6px; }
                input, textarea { width:100%; box-sizing:border-box; background:#0a0a0c; color:#f4f4f8; border:1px solid #2e2e38; border-radius:10px; padding:11px 12px; font-size:14px; }
                button { margin-top:16px; width:100%; background:#8b5cf6; color:#fff; border:none; border-radius:10px; padding:13px; font-size:15px; font-weight:600; cursor:pointer; }
                .err { background:#3b1116; color:#fca5a5; padding:10px 12px; border-radius:8px; margin-bottom:12px; font-size:13px; }
              </style>
            </head>
            <body>
              <div class="card">
                <h1>Qzyrium Clash · TV Import</h1>
                <p>Send a subscription URL or Clash YAML directly to your Android TV.</p>
                $errHtml
                $formHtml
              </div>
            </body>
            </html>
        """.trimIndent()
    }

    private fun renderSuccessHtml(): String = """
        <!doctype html>
        <html>
        <head>
          <meta charset="utf-8"/>
          <meta name="viewport" content="width=device-width,initial-scale=1"/>
          <title>Sent to TV</title>
          <style>
            body { margin:0; font-family: system-ui, sans-serif; background:#0a0a0c; color:#f4f4f8; display:flex; align-items:center; justify-content:center; min-height:100vh; }
            .card { background:#121216; border:1px solid #23a55a; border-radius:16px; padding:28px; text-align:center; max-width:380px; }
            h2 { color:#4ade80; margin:0 0 8px; }
            p { color:#a1a1aa; font-size:14px; }
          </style>
        </head>
        <body>
          <div class="card">
            <h2>Sent to Android TV</h2>
            <p>Qzyrium Clash is importing your profile now. You can close this page.</p>
          </div>
        </body>
        </html>
    """.trimIndent()

    private fun findLanIpv4(): String? = runCatching {
        val candidates = mutableListOf<Pair<Int, String>>()
        val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
        while (interfaces.hasMoreElements()) {
            val iface = interfaces.nextElement()
            if (!iface.isUp || iface.isLoopback || iface.isVirtual) continue
            val name = iface.name.orEmpty().lowercase()
            if (IGNORED_IFACE_PREFIXES.any { name.startsWith(it) }) continue
            val priority = when {
                name.startsWith("wlan") || name.startsWith("eth") || name.startsWith("en") -> 0
                else -> 1
            }
            val addrs = iface.inetAddresses
            while (addrs.hasMoreElements()) {
                val addr = addrs.nextElement()
                val ip = addr.hostAddress
                if (addr is Inet4Address && !addr.isLoopbackAddress && addr.isSiteLocalAddress && ip != null) {
                    candidates.add(priority to ip)
                }
            }
        }
        candidates.minByOrNull { it.first }?.second
    }.getOrNull()
}

/**
 * QR code matrix encoder backed by ZXing (supports arbitrary URL lengths, optimal mask selection,
 * and standard Error Correction Level M).
 */
object SimpleQrEncoder {
    fun encode(text: String): Array<BooleanArray>? = runCatching {
        if (text.isBlank()) return null
        val hints = mapOf(
            EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
            EncodeHintType.MARGIN to 1,
            EncodeHintType.CHARACTER_SET to "UTF-8",
        )
        val bitMatrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, 0, 0, hints)
        val size = bitMatrix.width
        Array(size) { row ->
            BooleanArray(size) { col -> bitMatrix.get(col, row) }
        }
    }.getOrNull()
}
