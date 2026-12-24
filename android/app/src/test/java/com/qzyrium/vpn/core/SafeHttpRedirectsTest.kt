package com.qzyrium.vpn.core

import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody
import okio.Buffer
import okio.BufferedSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.net.ProtocolException

class SafeHttpRedirectsTest {

    private data class StubReply(
        val code: Int,
        val location: String? = null,
        val payload: String = "ok",
    )

    private class CloseTrackingBody(
        private val bytes: ByteArray,
        private val onClose: () -> Unit,
    ) : ResponseBody() {
        override fun contentType() = "text/plain".toMediaType()
        override fun contentLength() = bytes.size.toLong()
        override fun source(): BufferedSource = Buffer().write(bytes)
        override fun close() {
            onClose()
            super.close()
        }
    }

    private class FakeHttpHarness(
        private val replies: Map<String, StubReply>,
    ) {
        val requestedUrls = mutableListOf<String>()
        val closedUrls = mutableListOf<String>()

        val client: OkHttpClient = OkHttpClient.Builder()
            .followRedirects(false)
            .followSslRedirects(false)
            .addInterceptor(Interceptor { chain ->
                val url = chain.request().url.toString()
                requestedUrls.add(url)
                val reply = replies[url] ?: error("Unexpected request URL: $url")
                val body = CloseTrackingBody(reply.payload.toByteArray()) {
                    closedUrls.add(url)
                }
                Response.Builder()
                    .request(chain.request())
                    .protocol(Protocol.HTTP_1_1)
                    .code(reply.code)
                    .message("HTTP ${reply.code}")
                    .apply {
                        if (reply.location != null) {
                            header("Location", reply.location)
                        }
                    }
                    .body(body)
                    .build()
            })
            .build()
    }

    private fun requestFor(url: okhttp3.HttpUrl) = okhttp3.Request.Builder().url(url).build()

    @Test
    fun followsAbsoluteAndRelativeRedirectsAndClosesIntermediateBodies() = runBlocking {
        val start = "https://example.com/start"
        val mid = "https://cdn.example.com/step1"
        val final = "https://cdn.example.com/final"
        val harness = FakeHttpHarness(
            mapOf(
                start to StubReply(301, location = mid),
                mid to StubReply(302, location = "/final"),
                final to StubReply(200, payload = "done"),
            ),
        )

        val response = SafeHttpRedirects.execute(
            client = harness.client,
            initialUrl = start.toHttpUrl(),
            maxRedirects = 3,
            validateUrl = {},
            buildRequest = ::requestFor,
        )

        response.use { resp ->
            assertEquals(200, resp.code)
            assertEquals(final, resp.request.url.toString())
            assertEquals("done", resp.body?.string())
        }
        assertEquals(listOf(start, mid, final), harness.requestedUrls)
        assertTrue(harness.closedUrls.contains(start))
        assertTrue(harness.closedUrls.contains(mid))
    }

    @Test
    fun rejectsInitialUrlBeforeMakingAnyNetworkCall() = runBlocking {
        val start = "https://internal.example.com/secret"
        val harness = FakeHttpHarness(emptyMap())

        try {
            SafeHttpRedirects.execute(
                client = harness.client,
                initialUrl = start.toHttpUrl(),
                maxRedirects = 3,
                validateUrl = { throw SsrfBlockedException("Blocked initial") },
                buildRequest = ::requestFor,
            )
            fail("Expected SsrfBlockedException")
        } catch (err: SsrfBlockedException) {
            assertEquals("Blocked initial", err.message)
        }

        assertTrue(harness.requestedUrls.isEmpty())
    }

    @Test
    fun blocksUntrustedRedirectTargetAndClosesRedirectResponse() = runBlocking {
        val start = "https://example.com/start"
        val blocked = "https://127.0.0.1/admin"
        val harness = FakeHttpHarness(
            mapOf(start to StubReply(302, location = blocked)),
        )

        try {
            SafeHttpRedirects.execute(
                client = harness.client,
                initialUrl = start.toHttpUrl(),
                maxRedirects = 3,
                validateUrl = { url ->
                    if (url.host == "127.0.0.1") {
                        throw SsrfBlockedException("Blocked redirect target")
                    }
                },
                buildRequest = ::requestFor,
            )
            fail("Expected SsrfBlockedException")
        } catch (err: SsrfBlockedException) {
            assertEquals("Blocked redirect target", err.message)
        }

        assertEquals(listOf(start), harness.requestedUrls)
        assertEquals(listOf(start), harness.closedUrls)
    }

    @Test
    fun enforcesMaxRedirectsAndInvokesCustomHandler() = runBlocking {
        val start = "https://example.com/0"
        val hop1 = "https://example.com/1"
        val hop2 = "https://example.com/2"
        val harness = FakeHttpHarness(
            mapOf(
                start to StubReply(307, location = hop1),
                hop1 to StubReply(308, location = hop2),
                hop2 to StubReply(200),
            ),
        )

        try {
            SafeHttpRedirects.execute(
                client = harness.client,
                initialUrl = start.toHttpUrl(),
                maxRedirects = 1,
                validateUrl = {},
                buildRequest = ::requestFor,
                onTooManyRedirects = { throw ProtocolException("limit hit") },
            )
            fail("Expected ProtocolException")
        } catch (err: ProtocolException) {
            assertEquals("limit hit", err.message)
        }

        assertEquals(listOf(start, hop1), harness.requestedUrls)
        assertEquals(listOf(start, hop1), harness.closedUrls)
    }

    @Test
    fun zeroMaxRedirectsReturnsRedirectResponseWithoutFollowing() = runBlocking {
        val start = "https://example.com/start"
        val harness = FakeHttpHarness(
            mapOf(start to StubReply(302, location = "https://example.com/next")),
        )

        val response = SafeHttpRedirects.execute(
            client = harness.client,
            initialUrl = start.toHttpUrl(),
            maxRedirects = 0,
            validateUrl = {},
            buildRequest = ::requestFor,
        )

        response.use { resp ->
            assertEquals(302, resp.code)
            assertEquals("https://example.com/next", resp.header("Location"))
            assertTrue(harness.closedUrls.isEmpty())
        }
        assertEquals(listOf(start), harness.requestedUrls)
        assertEquals(listOf(start), harness.closedUrls)
    }

    @Test
    fun missingLocationReturnsResponseWhenAllowedAndThrowsOtherwise() = runBlocking {
        val start = "https://example.com/start"
        val harnessReturn = FakeHttpHarness(mapOf(start to StubReply(302, location = null)))

        val resp = SafeHttpRedirects.execute(
            client = harnessReturn.client,
            initialUrl = start.toHttpUrl(),
            maxRedirects = 2,
            validateUrl = {},
            buildRequest = ::requestFor,
            returnOnMissingLocation = true,
        )
        resp.use {
            assertEquals(302, it.code)
        }
        assertEquals(listOf(start), harnessReturn.requestedUrls)

        val harnessFail = FakeHttpHarness(mapOf(start to StubReply(302, location = null)))
        try {
            SafeHttpRedirects.execute(
                client = harnessFail.client,
                initialUrl = start.toHttpUrl(),
                maxRedirects = 2,
                validateUrl = {},
                buildRequest = ::requestFor,
                returnOnMissingLocation = false,
                onMissingLocation = { throw ProtocolException("missing location") },
            )
            fail("Expected ProtocolException")
        } catch (err: ProtocolException) {
            assertEquals("missing location", err.message)
        }
        assertEquals(listOf(start), harnessFail.closedUrls)
    }

    @Test
    fun invalidRedirectLocationClosesResponseAndInvokesHandler() = runBlocking {
        val start = "https://example.com/start"
        val harness = FakeHttpHarness(
            mapOf(start to StubReply(302, location = "http://[invalid")),
        )

        try {
            SafeHttpRedirects.execute(
                client = harness.client,
                initialUrl = start.toHttpUrl(),
                maxRedirects = 2,
                validateUrl = {},
                buildRequest = ::requestFor,
                onInvalidRedirect = { throw SsrfBlockedException("invalid target") },
            )
            fail("Expected SsrfBlockedException")
        } catch (err: SsrfBlockedException) {
            assertEquals("invalid target", err.message)
        }

        assertEquals(listOf(start), harness.requestedUrls)
        assertEquals(listOf(start), harness.closedUrls)
    }
}
