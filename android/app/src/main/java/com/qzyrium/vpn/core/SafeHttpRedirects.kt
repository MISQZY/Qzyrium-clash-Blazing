package com.qzyrium.vpn.core

import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.net.ProtocolException

internal object SafeHttpRedirects {
    val REDIRECT_STATUS_CODES: Set<Int> = setOf(301, 302, 303, 307, 308)

    suspend fun execute(
        client: OkHttpClient,
        initialUrl: HttpUrl,
        maxRedirects: Int,
        validateUrl: (HttpUrl) -> Unit,
        buildRequest: (HttpUrl) -> Request,
        returnOnMissingLocation: Boolean = true,
        onMissingLocation: () -> Nothing = { throw ProtocolException("Missing redirect location") },
        onInvalidRedirect: () -> Nothing = { throw SsrfBlockedException("Invalid redirect URL") },
        onTooManyRedirects: () -> Nothing = { throw ProtocolException("Too many redirects") },
    ): Response {
        val hops = maxRedirects.coerceAtLeast(0)
        var currentUrl = initialUrl
        validateUrl(currentUrl)
        for (hop in 0..hops) {
            currentCoroutineContext().ensureActive()
            val resp = client.newCall(buildRequest(currentUrl)).awaitResponse()
            if (hops == 0 || resp.code !in REDIRECT_STATUS_CODES) {
                return resp
            }
            val location = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
            if (location == null) {
                if (returnOnMissingLocation) {
                    return resp
                }
                resp.close()
                if (hop == hops) {
                    onTooManyRedirects()
                }
                onMissingLocation()
            }
            val resolved = resp.request.url.resolve(location)
            resp.close()
            if (hop == hops) {
                onTooManyRedirects()
            }
            if (resolved == null) {
                onInvalidRedirect()
            }
            validateUrl(resolved)
            currentUrl = resolved
        }
        onTooManyRedirects()
    }
}
