package com.qzyrium.vpn.tv

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.qzyrium.vpn.core.NetworkClients
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URLDecoder
import java.security.MessageDigest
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
    private val isRu: () -> Boolean = { false },
) {
    companion object {
        private const val MAX_HEADERS = 64
        private const val MAX_HEADER_LINE_BYTES = 4096
        private const val MAX_BODY_BYTES = 2_000_000
        private const val REQUEST_DEADLINE_MS = 10_000L
        private const val SOCKET_READ_SLICE_MS = 5_000L
        private val IGNORED_IFACE_PREFIXES = listOf(
            "rmnet", "ccmni", "tun", "tap", "ppp", "p2p", "dummy", "veth", "docker", "lo",
        )
    }

    private class HeaderLineTooLongException : Exception("Header line exceeds $MAX_HEADER_LINE_BYTES bytes")
    private class RequestDeadlineExceededException : Exception("Request deadline exceeded")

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
        val bindAddress = runCatching { InetAddress.getByName(lanIp) }.getOrNull() ?: return null
        val socket = runCatching { ServerSocket(0, 16, bindAddress) }.getOrNull() ?: return null
        val token = NetworkClients.generateRandomHexToken(12)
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

    private fun t(ru: String, en: String): String = if (isRu()) ru else en

    private fun handleClient(socket: Socket) {
        runCatching {
            socket.use { sock ->
                val deadlineNanos = System.nanoTime() + REQUEST_DEADLINE_MS * 1_000_000L
                applyRemainingTimeout(sock, deadlineNanos)
                val input = sock.getInputStream()
                val requestLine = try {
                    readAsciiLine(sock, input, deadlineNanos) ?: return
                } catch (_: HeaderLineTooLongException) {
                    writeHtmlResponse(
                        sock,
                        431,
                        renderFormHtml(null, t("Заголовок запроса слишком большой.", "Request header is too large.")),
                    )
                    return
                }
                val parts = requestLine.split(" ")
                val method = parts.getOrNull(0).orEmpty()
                val target = parts.getOrNull(1).orEmpty()
                val queryToken = extractQueryParam(target, "token")

                var contentLength = 0
                var headerCount = 0
                var sawHeadersEnd = false
                while (headerCount < MAX_HEADERS) {
                    val header = try {
                        readAsciiLine(sock, input, deadlineNanos) ?: break
                    } catch (_: HeaderLineTooLongException) {
                        writeHtmlResponse(
                            sock,
                            431,
                            renderFormHtml(null, t("Заголовок запроса слишком большой.", "Request header is too large.")),
                        )
                        return
                    }
                    if (header.isEmpty()) {
                        sawHeadersEnd = true
                        break
                    }
                    headerCount++
                    if (header.startsWith("Content-Length:", ignoreCase = true)) {
                        contentLength = header.substringAfter(":").trim().toIntOrNull() ?: -1
                    }
                }
                if (!sawHeadersEnd) {
                    writeHtmlResponse(
                        sock,
                        431,
                        renderFormHtml(null, t("Слишком много заголовков запроса.", "Too many request headers.")),
                    )
                    return
                }

                val expectedToken = sessionToken
                if (expectedToken.isBlank()) return

                if (method.equals("POST", ignoreCase = true)) {
                    if (queryToken != null && !constantTimeEquals(queryToken, expectedToken)) {
                        writeHtmlResponse(
                            sock,
                            403,
                            renderFormHtml(
                                null,
                                t(
                                    "Сессия импорта недействительна или истекла. Отсканируйте QR-код на ТВ повторно.",
                                    "Invalid or expired import session. Re-scan the QR code on your TV.",
                                ),
                            ),
                        )
                        return
                    }
                    if (contentLength !in 1..MAX_BODY_BYTES) {
                        writeHtmlResponse(
                            sock,
                            413,
                            renderFormHtml(
                                null,
                                t(
                                    "Данные пусты или превышают лимит 2 МБ.",
                                    "Payload is empty or exceeds 2 MB limit.",
                                ),
                            ),
                        )
                        return
                    }
                    val bodyBytes = readExactBytes(sock, input, contentLength, deadlineNanos)
                    if (bodyBytes == null) {
                        writeHtmlResponse(
                            sock,
                            400,
                            renderFormHtml(null, t("Неполное тело запроса.", "Incomplete request payload.")),
                        )
                        return
                    }
                    val form = parseForm(String(bodyBytes, Charsets.UTF_8))
                    val suppliedToken = form["token"] ?: queryToken
                    if (!constantTimeEquals(suppliedToken, expectedToken)) {
                        writeHtmlResponse(
                            sock,
                            403,
                            renderFormHtml(
                                null,
                                t(
                                    "Сессия импорта недействительна или истекла. Отсканируйте QR-код на ТВ повторно.",
                                    "Invalid or expired import session. Re-scan the QR code on your TV.",
                                ),
                            ),
                        )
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
                            onImportYaml(name ?: t("Импорт с ТВ", "TV Import"), yaml)
                            true
                        }
                        else -> false
                    }
                    writeHtmlResponse(
                        sock,
                        200,
                        if (ok) {
                            renderSuccessHtml()
                        } else {
                            renderFormHtml(
                                expectedToken,
                                t("Введите URL подписки или YAML.", "Enter a subscription URL or YAML."),
                            )
                        },
                    )
                } else {
                    if (!constantTimeEquals(queryToken, expectedToken)) {
                        writeHtmlResponse(
                            sock,
                            403,
                            renderFormHtml(
                                null,
                                t(
                                    "Откройте эту страницу, отсканировав QR-код на вашем ТВ.",
                                    "Please open this page by scanning the QR code on your TV.",
                                ),
                            ),
                        )
                    } else {
                        writeHtmlResponse(sock, 200, renderFormHtml(expectedToken, null))
                    }
                }
            }
        }
    }

    internal fun constantTimeEquals(supplied: String?, expected: String): Boolean {
        if (supplied.isNullOrEmpty() || expected.isEmpty()) return false
        return MessageDigest.isEqual(
            supplied.toByteArray(Charsets.UTF_8),
            expected.toByteArray(Charsets.UTF_8),
        )
    }

    private fun applyRemainingTimeout(socket: Socket, deadlineNanos: Long) {
        val remainingMs = (deadlineNanos - System.nanoTime()) / 1_000_000L
        if (remainingMs <= 0L) throw RequestDeadlineExceededException()
        socket.soTimeout = remainingMs.coerceAtMost(SOCKET_READ_SLICE_MS).toInt()
    }

    private fun readAsciiLine(socket: Socket, input: InputStream, deadlineNanos: Long): String? {
        val out = ByteArrayOutputStream(128)
        var bytesRead = 0
        while (true) {
            if (bytesRead % 256 == 0) {
                applyRemainingTimeout(socket, deadlineNanos)
            }
            val b = try {
                input.read()
            } catch (_: SocketTimeoutException) {
                throw RequestDeadlineExceededException()
            }
            if (b == -1) {
                return if (bytesRead == 0) null else out.toString(Charsets.ISO_8859_1.name())
            }
            if (b == '\n'.code) break
            bytesRead++
            if (bytesRead > MAX_HEADER_LINE_BYTES) {
                throw HeaderLineTooLongException()
            }
            if (b != '\r'.code) out.write(b)
        }
        return out.toString(Charsets.ISO_8859_1.name())
    }

    private fun readExactBytes(
        socket: Socket,
        input: InputStream,
        length: Int,
        deadlineNanos: Long,
    ): ByteArray? {
        val buf = ByteArray(length)
        var offset = 0
        while (offset < length) {
            applyRemainingTimeout(socket, deadlineNanos)
            val read = try {
                input.read(buf, offset, length - offset)
            } catch (_: SocketTimeoutException) {
                return null
            }
            if (read <= 0) return null
            offset += read
        }
        return buf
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
            400 -> "Bad Request"
            403 -> "Forbidden"
            408 -> "Request Timeout"
            413 -> "Payload Too Large"
            431 -> "Request Header Fields Too Large"
            else -> "Error"
        }
        val bytes = html.toByteArray(Charsets.UTF_8)
        val headers = buildString {
            append("HTTP/1.1 $statusCode $reason\r\n")
            append("Content-Type: text/html; charset=utf-8\r\n")
            append("Content-Length: ${bytes.size}\r\n")
            append("Cache-Control: no-store\r\n")
            append("Referrer-Policy: no-referrer\r\n")
            append("X-Frame-Options: DENY\r\n")
            append("Connection: close\r\n\r\n")
        }
        val out = socket.getOutputStream()
        out.write(headers.toByteArray(Charsets.US_ASCII))
        out.write(bytes)
        out.flush()
    }

    internal fun escapeHtml(raw: String): String = raw
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("\"", "&quot;")
        .replace("'", "&#39;")

    internal fun renderFormHtml(token: String?, error: String?): String {
        val ru = isRu()
        val lang = if (ru) "ru" else "en"
        val errHtml = if (error != null) "<div class='err'>${escapeHtml(error)}</div>" else ""
        val formHtml = if (token != null) {
            """
            <form method="POST" action="/">
              <input type="hidden" name="token" value="${escapeHtml(token)}" />
              <label>${escapeHtml(t("Название профиля (необязательно)", "Profile Name (optional)"))}</label>
              <input name="name" placeholder="${escapeHtml(t("Моя подписка", "My Subscription"))}" />
              <label>${escapeHtml(t("URL подписки (https://... или vless://...)", "Subscription URL (https://... or vless://...)"))}</label>
              <input name="url" placeholder="https://example.com/sub" />
              <label>${escapeHtml(t("Или вставьте YAML / ссылки узлов", "Or paste YAML / share links"))}</label>
              <textarea name="yaml" rows="6" placeholder="proxies: ..."></textarea>
              <button type="submit">${escapeHtml(t("Отправить на ТВ", "Send to TV"))}</button>
            </form>
            """.trimIndent()
        } else {
            ""
        }
        return """
            <!doctype html>
            <html lang="$lang">
            <head>
              <meta charset="utf-8"/>
              <meta name="viewport" content="width=device-width,initial-scale=1"/>
              <title>${escapeHtml(t("Qzyrium · Импорт на ТВ", "Qzyrium TV Import"))}</title>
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
                <h1>${escapeHtml(t("Qzyrium Clash · Импорт на ТВ", "Qzyrium Clash · TV Import"))}</h1>
                <p>${escapeHtml(t("Отправьте ссылку подписки или Clash YAML напрямую на ваш Android TV.", "Send a subscription URL or Clash YAML directly to your Android TV."))}</p>
                $errHtml
                $formHtml
              </div>
            </body>
            </html>
        """.trimIndent()
    }

    internal fun renderSuccessHtml(): String {
        val lang = if (isRu()) "ru" else "en"
        return """
            <!doctype html>
            <html lang="$lang">
            <head>
              <meta charset="utf-8"/>
              <meta name="viewport" content="width=device-width,initial-scale=1"/>
              <title>${escapeHtml(t("Отправлено на ТВ", "Sent to TV"))}</title>
              <style>
                body { margin:0; font-family: system-ui, sans-serif; background:#0a0a0c; color:#f4f4f8; display:flex; align-items:center; justify-content:center; min-height:100vh; }
                .card { background:#121216; border:1px solid #23a55a; border-radius:16px; padding:28px; text-align:center; max-width:380px; }
                h2 { color:#4ade80; margin:0 0 8px; }
                p { color:#a1a1aa; font-size:14px; }
              </style>
            </head>
            <body>
              <div class="card">
                <h2>${escapeHtml(t("Отправлено на Android TV", "Sent to Android TV"))}</h2>
                <p>${escapeHtml(t("Qzyrium Clash уже импортирует ваш профиль. Эту страницу можно закрыть.", "Qzyrium Clash is importing your profile now. You can close this page."))}</p>
              </div>
            </body>
            </html>
        """.trimIndent()
    }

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
