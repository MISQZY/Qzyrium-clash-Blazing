package com.qzyrium.vpn.tv

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.SafeImageLoader
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.BufferedInputStream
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
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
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
    private val clockMs: () -> Long = System::currentTimeMillis,
    private val onSessionEnded: (() -> Unit)? = null,
) {
    companion object {
        internal const val SESSION_TTL_MS = 10L * 60L * 1000L
        internal const val MAX_INVALID_TOKEN_ATTEMPTS = 10
        internal const val MAX_URL_LENGTH = 8192
        internal const val MAX_YAML_BYTES = 1_500_000
        internal const val CSP_HEADER_VALUE =
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'"

        private const val MAX_HEADERS = 64
        private const val MAX_HEADER_LINE_BYTES = 4096
        private const val MAX_BODY_BYTES = 2_000_000
        private const val REQUEST_DEADLINE_MS = 10_000L
        private const val SOCKET_READ_SLICE_MS = 5_000L
        private const val ACCEPT_POLL_TIMEOUT_MS = 30_000
        private val IGNORED_IFACE_PREFIXES = listOf(
            "rmnet", "ccmni", "tun", "tap", "ppp", "p2p", "dummy", "veth", "docker", "lo",
        )
        private val YAML_KEY_LINE_REGEX = Regex("""^[A-Za-z0-9_.-]+\s*:(?:\s|$)""")
        private val SHARE_LINK_PREFIXES = listOf(
            "vless://", "vmess://", "trojan://", "ss://", "ssr://",
            "hysteria://", "hysteria2://", "hy2://", "tuic://",
            "wg://", "wireguard://", "anytls://",
        )
        private val URL_SHARE_LINK_PREFIXES = SHARE_LINK_PREFIXES
        private val MARKUP_PREFIXES = listOf("<!doctype", "<html", "<script", "<svg", "<?xml")

        internal fun isValidImportUrl(raw: String): Boolean {
            val trimmed = raw.trim()
            if (trimmed.isEmpty() || trimmed.length > MAX_URL_LENGTH) return false
            if (trimmed.any { it.isISOControl() }) return false
            val lower = trimmed.lowercase()
            if (URL_SHARE_LINK_PREFIXES.any { lower.startsWith(it) }) {
                return trimmed.length > trimmed.indexOf("://") + 3
            }
            val parsed = trimmed.toHttpUrlOrNull() ?: return false
            if (!parsed.scheme.equals("https", ignoreCase = true)) return false
            if (parsed.username.isNotEmpty() || parsed.password.isNotEmpty()) return false
            val host = parsed.host
            if (!host.contains('.') && !host.contains(':')) return false
            if (SafeImageLoader.isBlockedHostSyntax(host)) return false
            return true
        }

        internal fun isValidImportYaml(raw: String): Boolean {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return false
            if (trimmed.toByteArray(Charsets.UTF_8).size > MAX_YAML_BYTES) return false
            if (trimmed.any { ch -> ch == '\u0000' || (ch.isISOControl() && ch != '\n' && ch != '\r' && ch != '\t') }) {
                return false
            }
            val lowerStart = trimmed.take(64).trimStart('\uFEFF', ' ', '\t', '\r', '\n').lowercase()
            if (MARKUP_PREFIXES.any { lowerStart.startsWith(it) }) return false

            for (rawLine in trimmed.lineSequence()) {
                val line = rawLine.trim()
                if (line.isEmpty() || line.startsWith("#")) continue
                val lowerLine = line.lowercase()
                if (SHARE_LINK_PREFIXES.any { lowerLine.startsWith(it) }) {
                    return true
                }
                if (YAML_KEY_LINE_REGEX.containsMatchIn(line)) {
                    return true
                }
            }
            return false
        }
    }

    private class HeaderLineTooLongException : Exception("Header line exceeds $MAX_HEADER_LINE_BYTES bytes")
    private class RequestDeadlineExceededException : Exception("Request deadline exceeded")

    @Volatile
    private var serverSocket: ServerSocket? = null

    @Volatile
    private var workerPool: ExecutorService? = null

    @Volatile
    private var sessionToken: String = ""

    private val sessionLock = Any()
    private val lastActivityMs = AtomicLong(0L)
    private val invalidTokenAttempts = AtomicInteger(0)
    private val invalidTokenAttemptsByIp = HashMap<String, Int>()
    private val ipCooldownUntilMs = HashMap<String, Long>()
    private var sessionAccepted: Boolean = false

    @Volatile
    var boundUrl: String? = null
        private set

    internal fun isSessionExpired(nowMs: Long = clockMs()): Boolean {
        val last = lastActivityMs.get()
        return last <= 0L || (nowMs - last) >= SESSION_TTL_MS
    }

    internal fun touchSession(nowMs: Long = clockMs()) {
        lastActivityMs.set(nowMs)
    }

    /**
     * Records an invalid-token attempt. Returns `true` once [MAX_INVALID_TOKEN_ATTEMPTS]
     * consecutive invalid attempts have been reached and the session must be terminated.
     */
    internal fun recordInvalidTokenAttempt(): Boolean =
        invalidTokenAttempts.incrementAndGet() >= MAX_INVALID_TOKEN_ATTEMPTS

    private fun isIpRateLimited(remoteIp: String?, nowMs: Long = clockMs()): Boolean {
        if (remoteIp.isNullOrBlank()) return false
        return synchronized(sessionLock) {
            val until = ipCooldownUntilMs[remoteIp] ?: return@synchronized false
            if (nowMs < until) {
                true
            } else {
                ipCooldownUntilMs.remove(remoteIp)
                false
            }
        }
    }

    private fun recordInvalidTokenAttemptForIp(remoteIp: String?): Pair<Int, Boolean> {
        val nowMs = clockMs()
        val ipAttempts = synchronized(sessionLock) {
            if (!remoteIp.isNullOrBlank()) {
                if (invalidTokenAttemptsByIp.size >= 256 && remoteIp !in invalidTokenAttemptsByIp) {
                    invalidTokenAttemptsByIp.clear()
                    ipCooldownUntilMs.clear()
                }
                val next = (invalidTokenAttemptsByIp[remoteIp] ?: 0) + 1
                invalidTokenAttemptsByIp[remoteIp] = next
                if (next >= 3) {
                    ipCooldownUntilMs[remoteIp] = nowMs + minOf(next * 250L, 1500L)
                }
                next
            } else {
                1
            }
        }
        val globalTrip = recordInvalidTokenAttempt()
        return ipAttempts to globalTrip
    }

    internal fun resetInvalidTokenAttempts() {
        invalidTokenAttempts.set(0)
        synchronized(sessionLock) {
            invalidTokenAttemptsByIp.clear()
            ipCooldownUntilMs.clear()
        }
    }

    internal fun currentInvalidTokenAttempts(): Int = invalidTokenAttempts.get()

    fun start(): String? {
        stop()
        val lanIp = findLanIpv4() ?: "127.0.0.1"
        val bindAddress = runCatching { InetAddress.getByName(lanIp) }.getOrNull() ?: return null
        val socket = runCatching { ServerSocket(0, 16, bindAddress) }.getOrNull() ?: return null
        runCatching { socket.soTimeout = ACCEPT_POLL_TIMEOUT_MS }
        val token = NetworkClients.generateRandomHexToken(12)
        val pool = Executors.newFixedThreadPool(4) { r ->
            Thread(r, "qzyrium-tv-import-worker").apply { isDaemon = true }
        }

        synchronized(sessionLock) {
            serverSocket = socket
            workerPool = pool
            sessionToken = token
            sessionAccepted = false
            lastActivityMs.set(clockMs())
            invalidTokenAttempts.set(0)
            invalidTokenAttemptsByIp.clear()
            ipCooldownUntilMs.clear()
            boundUrl = "http://$lanIp:${socket.localPort}/?token=$token"
        }
        val url = boundUrl

        thread(isDaemon = true, name = "qzyrium-tv-web-import") {
            while (!socket.isClosed) {
                val client = try {
                    socket.accept()
                } catch (_: SocketTimeoutException) {
                    if (isSessionExpired()) {
                        stopInternal(notify = true)
                        break
                    }
                    continue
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
        stopInternal(notify = false)
    }

    private fun stopInternal(notify: Boolean) {
        val (wasActive, sockToClose, poolToStop) = synchronized(sessionLock) {
            val active = boundUrl != null || sessionToken.isNotEmpty() || serverSocket != null
            boundUrl = null
            sessionToken = ""
            sessionAccepted = false
            lastActivityMs.set(0L)
            invalidTokenAttempts.set(0)
            invalidTokenAttemptsByIp.clear()
            ipCooldownUntilMs.clear()
            val s = serverSocket
            serverSocket = null
            val p = workerPool
            workerPool = null
            Triple(active, s, p)
        }
        runCatching { sockToClose?.close() }
        runCatching { poolToStop?.shutdownNow() }
        if (notify && wasActive) {
            runCatching { onSessionEnded?.invoke() }
        }
    }

    private fun t(ru: String, en: String): String = if (isRu()) ru else en

    private fun handleClient(socket: Socket) {
        var shouldStopSession = false
        val remoteIp = runCatching { socket.inetAddress?.hostAddress }.getOrNull()
        runCatching {
            socket.use { sock ->
                try {
                    val deadlineNanos = System.nanoTime() + REQUEST_DEADLINE_MS * 1_000_000L
                    applyRemainingTimeout(sock, deadlineNanos)
                    val input = BufferedInputStream(sock.getInputStream(), 8192)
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
                    var sawContentLength = false
                    var sawTransferEncoding = false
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
                        if (header.startsWith("Transfer-Encoding:", ignoreCase = true)) {
                            sawTransferEncoding = true
                        } else if (header.startsWith("Content-Length:", ignoreCase = true)) {
                            if (sawContentLength) {
                                writeHtmlResponse(
                                    sock,
                                    400,
                                    renderFormHtml(null, t("Дублирующийся заголовок Content-Length.", "Duplicate Content-Length header.")),
                                )
                                return
                            }
                            sawContentLength = true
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
                    if (sawTransferEncoding) {
                        writeHtmlResponse(
                            sock,
                            400,
                            renderFormHtml(null, t("Transfer-Encoding не поддерживается.", "Transfer-Encoding is not supported.")),
                        )
                        return
                    }

                    val expectedToken = sessionToken
                    if (expectedToken.isBlank()) return

                    if (isSessionExpired()) {
                        writeHtmlResponse(
                            sock,
                            403,
                            renderFormHtml(
                                null,
                                t(
                                    "Сессия импорта истекла. Откройте импорт на ТВ заново.",
                                    "Import session has expired. Re-open TV import to generate a new QR code.",
                                ),
                            ),
                        )
                        shouldStopSession = true
                        return
                    }

                    if (isIpRateLimited(remoteIp)) {
                        writeHtmlResponse(
                            sock,
                            429,
                            renderFormHtml(
                                null,
                                t(
                                    "Слишком много запросов. Подождите пару секунд и повторите попытку.",
                                    "Too many requests. Please wait a moment and try again.",
                                ),
                            ),
                        )
                        return
                    }

                    if (method.equals("POST", ignoreCase = true)) {
                        if (queryToken != null && !constantTimeEquals(queryToken, expectedToken)) {
                            val (_, limitReached) = recordInvalidTokenAttemptForIp(remoteIp)
                            writeHtmlResponse(
                                sock,
                                403,
                                renderFormHtml(
                                    null,
                                    if (limitReached) {
                                        t(
                                            "Слишком много неверных попыток. Сессия закрыта — откройте импорт на ТВ заново.",
                                            "Too many invalid attempts. Session closed — re-open TV import to generate a new QR code.",
                                        )
                                    } else {
                                        t(
                                            "Сессия импорта недействительна или истекла. Отсканируйте QR-код на ТВ повторно.",
                                            "Invalid or expired import session. Re-scan the QR code on your TV.",
                                        )
                                    },
                                ),
                            )
                            if (limitReached) shouldStopSession = true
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
                            val (_, limitReached) = recordInvalidTokenAttemptForIp(remoteIp)
                            writeHtmlResponse(
                                sock,
                                403,
                                renderFormHtml(
                                    null,
                                    if (limitReached) {
                                        t(
                                            "Слишком много неверных попыток. Сессия закрыта — откройте импорт на ТВ заново.",
                                            "Too many invalid attempts. Session closed — re-open TV import to generate a new QR code.",
                                        )
                                    } else {
                                        t(
                                            "Сессия импорта недействительна или истекла. Отсканируйте QR-код на ТВ повторно.",
                                            "Invalid or expired import session. Re-scan the QR code on your TV.",
                                        )
                                    },
                                ),
                            )
                            if (limitReached) shouldStopSession = true
                            return
                        }

                        touchSession()
                        resetInvalidTokenAttempts()

                        val name = form["name"]?.trim()?.take(128)?.takeIf { it.isNotBlank() }
                        val subUrl = form["url"]?.trim()?.takeIf { it.isNotBlank() }
                        val yaml = form["yaml"]?.trim()?.takeIf { it.isNotBlank() }

                        when {
                            subUrl != null -> {
                                if (!isValidImportUrl(subUrl)) {
                                    writeHtmlResponse(
                                        sock,
                                        400,
                                        renderFormHtml(
                                            expectedToken,
                                            t(
                                                "Некорректный URL подписки. Введите внешний адрес https:// или ссылку узла (vless://, vmess://, trojan://, ss:// и др.).",
                                                "Invalid subscription URL. Please enter a valid external https:// URL or a supported share link (vless://, vmess://, trojan://, ss://, etc.).",
                                            ),
                                        ),
                                    )
                                } else {
                                    val claimed = synchronized(sessionLock) {
                                        val active = serverSocket != null &&
                                            !sessionAccepted &&
                                            !isSessionExpired() &&
                                            constantTimeEquals(sessionToken, expectedToken)
                                        if (active) sessionAccepted = true
                                        active
                                    }
                                    if (!claimed) {
                                        writeHtmlResponse(
                                            sock,
                                            403,
                                            renderFormHtml(null, t("Сессия импорта уже использована или закрыта.", "Import session is already used or closed.")),
                                        )
                                        return
                                    }
                                    shouldStopSession = true
                                    onImportUrl(subUrl, name)
                                    writeHtmlResponse(sock, 200, renderSuccessHtml())
                                }
                            }
                            yaml != null -> {
                                if (!isValidImportYaml(yaml)) {
                                    writeHtmlResponse(
                                        sock,
                                        400,
                                        renderFormHtml(
                                            expectedToken,
                                            t(
                                                "Некорректный YAML или список узлов. Проверьте формат и размер.",
                                                "Invalid YAML or share links. Please check the format and size.",
                                            ),
                                        ),
                                    )
                                } else {
                                    val claimed = synchronized(sessionLock) {
                                        val active = serverSocket != null &&
                                            !sessionAccepted &&
                                            !isSessionExpired() &&
                                            constantTimeEquals(sessionToken, expectedToken)
                                        if (active) sessionAccepted = true
                                        active
                                    }
                                    if (!claimed) {
                                        writeHtmlResponse(
                                            sock,
                                            403,
                                            renderFormHtml(null, t("Сессия импорта уже использована или закрыта.", "Import session is already used or closed.")),
                                        )
                                        return
                                    }
                                    shouldStopSession = true
                                    onImportYaml(name ?: t("Импорт с ТВ", "TV Import"), yaml)
                                    writeHtmlResponse(sock, 200, renderSuccessHtml())
                                }
                            }
                            else -> {
                                writeHtmlResponse(
                                    sock,
                                    400,
                                    renderFormHtml(
                                        expectedToken,
                                        t("Введите URL подписки или YAML.", "Enter a subscription URL or YAML."),
                                    ),
                                )
                            }
                        }
                    } else if (method.equals("GET", ignoreCase = true)) {
                        if (!constantTimeEquals(queryToken, expectedToken)) {
                            val (_, limitReached) = recordInvalidTokenAttemptForIp(remoteIp)
                            writeHtmlResponse(
                                sock,
                                403,
                                renderFormHtml(
                                    null,
                                    if (limitReached) {
                                        t(
                                            "Слишком много неверных попыток. Сессия закрыта — откройте импорт на ТВ заново.",
                                            "Too many invalid attempts. Session closed — re-open TV import to generate a new QR code.",
                                        )
                                    } else {
                                        t(
                                            "Откройте эту страницу, отсканировав QR-код на вашем ТВ.",
                                            "Please open this page by scanning the QR code on your TV.",
                                        )
                                    },
                                ),
                            )
                            if (limitReached) shouldStopSession = true
                        } else {
                            touchSession()
                            resetInvalidTokenAttempts()
                            writeHtmlResponse(sock, 200, renderFormHtml(expectedToken, null))
                        }
                    } else {
                        writeHtmlResponse(
                            sock,
                            405,
                            renderFormHtml(null, t("Метод запроса не поддерживается.", "Method not allowed.")),
                        )
                    }
                } catch (_: RequestDeadlineExceededException) {
                    runCatching {
                        writeHtmlResponse(
                            sock,
                            408,
                            renderFormHtml(null, t("Превышено время ожидания запроса.", "Request timed out.")),
                        )
                    }
                }
            }
        }
        if (shouldStopSession) {
            stopInternal(notify = true)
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
                throw RequestDeadlineExceededException()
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

    internal fun buildHtmlResponseHeaders(statusCode: Int, contentLength: Int): String {
        val reason = when (statusCode) {
            200 -> "OK"
            400 -> "Bad Request"
            403 -> "Forbidden"
            405 -> "Method Not Allowed"
            408 -> "Request Timeout"
            413 -> "Payload Too Large"
            431 -> "Request Header Fields Too Large"
            else -> "Error"
        }
        return buildString {
            append("HTTP/1.1 $statusCode $reason\r\n")
            append("Content-Type: text/html; charset=utf-8\r\n")
            append("Content-Length: $contentLength\r\n")
            append("Content-Security-Policy: $CSP_HEADER_VALUE\r\n")
            append("X-Content-Type-Options: nosniff\r\n")
            append("Cache-Control: no-store\r\n")
            append("Referrer-Policy: no-referrer\r\n")
            append("X-Frame-Options: DENY\r\n")
            append("Connection: close\r\n\r\n")
        }
    }

    private fun writeHtmlResponse(socket: Socket, statusCode: Int, html: String) {
        val bytes = html.toByteArray(Charsets.UTF_8)
        val headers = buildHtmlResponseHeaders(statusCode, bytes.size)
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
              <label>${escapeHtml(t("URL подписки (https://...)", "Subscription URL (https://...)"))}</label>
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
