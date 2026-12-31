package com.cheers.android.data.submissions

import com.cheers.android.data.AuthTestHarness
import com.cheers.android.data.jsonResponse
import com.cheers.android.data.loginResponse
import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.ConsentGrant
import com.cheers.android.data.api.ContextReference
import com.cheers.android.data.api.SendMessageRequest
import com.cheers.android.data.auth.SessionIdentity
import com.cheers.contracts.ProtoJson
import java.io.IOException
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Request
import okhttp3.mockwebserver.MockResponse
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import retrofit2.Retrofit
import retrofit2.converter.kotlinx.serialization.asConverterFactory
import okhttp3.MediaType.Companion.toMediaType

class MessageSubmissionsTest {
    @get:Rule val temporary = TemporaryFolder()
    private val channel = "00000000-0000-4000-8000-000000000001"
    private val message = "00000000-0000-4000-8000-000000000002"
    private fun receipt(id: String) = """{"submission_id":"$id","message_id":"$message","submission_status":"COMMITTED","accepted_at":"2026-12-28T00:00:00Z","future":{}}"""
    private fun projection() = jsonResponse("""{"msg_id":"$message","channel_id":"$channel","content":"Hello","channel_seq":9223372036854775807}""")
    private suspend fun failure(block: suspend () -> Unit): Exception {
        try { block() } catch (e: Exception) { return e }
        error("Expected error")
    }

    @Test fun mountedApiUsesV2SendV1ProjectionAndNeverLegacyPost() = runBlocking {
        AuthTestHarness(temporary.newFolder()).use { h ->
            val base = h.server.url("/cheers/api/v1/").toString()
            val session = h.auth.login(base, "viewer", "password")
            val client = h.protectedClient(session)
            val api = Retrofit.Builder().baseUrl(base).client(client)
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType())).build().create(CheersApi::class.java)
            val outbox = SubmissionOutbox(temporary.newFolder())
            val repository = MessageSubmissions(outbox) { api }
            var captured = ""
            h.route = { req ->
                assertEquals("Bearer access-1", req.getHeader("Authorization"))
                when (req.path) {
                    "/cheers/api/v2/channels/$channel/messages" -> {
                        captured = req.body.readUtf8()
                        val parsed = ProtoJson.parse(captured, com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()) as com.cheers.contracts.chat.v2.SendMessageRequest
                        jsonResponse(receipt(parsed.submissionId), 201)
                    }
                    "/cheers/api/v1/channels/$channel/messages/$message" -> projection()
                    else -> MockResponse().setResponseCode(404)
                }
            }
            val value = repository.send(session.identity, channel, SendMessageRequest("Hello", contextPrompt = "Extra text",
                contextRefs = listOf(ContextReference("messages.read", buildJsonObject { put("before_seq", Long.MAX_VALUE) }))), "Hello")
            assertEquals(Long.MAX_VALUE, value.message.channelSeq)
            val parsed = ProtoJson.parse(captured, com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()) as com.cheers.contracts.chat.v2.SendMessageRequest
            assertEquals("Extra text", parsed.contextPrompt)
            assertEquals("{\"before_seq\":9223372036854775807}", parsed.contextRefsList.single().read.paramsJson)
            assertNull(repository.pending(session.identity, channel))
            assertEquals(1, h.requests.count { it.method == "POST" && it.path?.endsWith("/messages") == true })
        }
    }

    @Test fun projectionFailureRetainsCommitAndReloginRecoversWithoutAnotherPost() = runBlocking {
        AuthTestHarness(temporary.newFolder()).use { h ->
            val first = h.login()
            val client = h.protectedClient(first)
            var currentApi = Retrofit.Builder().baseUrl(h.base).client(client)
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType())).build().create(CheersApi::class.java)
            val directory = temporary.newFolder()
            val outbox = SubmissionOutbox(directory)
            val repository = MessageSubmissions(outbox) { currentApi }
            var id = ""
            var ready = false
            h.route = { req -> when {
                req.path?.endsWith("/auth/login") == true -> loginResponse()
                req.method == "POST" && req.path?.endsWith("/messages") == true -> {
                    val payload = ProtoJson.parse(req.body.readUtf8(), com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()) as com.cheers.contracts.chat.v2.SendMessageRequest
                    id = payload.submissionId; jsonResponse(receipt(id), 201)
                }
                req.path?.contains("/submissions/") == true -> jsonResponse(receipt(id))
                ready -> projection()
                else -> MockResponse().setResponseCode(503)
            } }
            failure { repository.send(first.identity, channel, SendMessageRequest("Hello"), " Hello ") }
            assertNotNull(repository.pending(first.identity, channel)?.receipt)
            val next = h.login()
            assertNotEquals(first.loginEpoch, next.loginEpoch)
            currentApi = Retrofit.Builder().baseUrl(h.base).client(h.protectedClient(next))
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType())).build().create(CheersApi::class.java)
            ready = true
            val relaunched = MessageSubmissions(SubmissionOutbox(directory)) { currentApi }
            val recovered = relaunched.recover(next.identity, channel)!!
            assertEquals(id, recovered.pending.id)
            assertEquals(" Hello ", recovered.pending.draft)
            assertEquals(message, recovered.message.msgId)
            assertNull(relaunched.pending(next.identity, channel))
            assertEquals(1, h.requests.count { it.method == "POST" && it.path?.endsWith("/messages") == true })
        }
    }

    @Test fun malformedProxyRefusalsRequireOriginalReceiptLookup() = runBlocking {
        for (status in listOf(400, 413)) {
            AuthTestHarness(temporary.newFolder()).use { h ->
                val session = h.login()
                val api = Retrofit.Builder().baseUrl(h.base).client(h.protectedClient(session))
                    .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType()))
                    .build().create(CheersApi::class.java)
                val directory = temporary.newFolder()
                val first = MessageSubmissions(SubmissionOutbox(directory)) { api }
                h.route = { MockResponse().setResponseCode(status).setBody("<html>Proxy error</html>") }
                val failure = failure {
                    first.send(session.identity, channel, SendMessageRequest("Hello"), "Hello")
                } as SubmissionFailure
                assertEquals("UNEXPECTED_RESPONSE", failure.code)
                val relaunched = MessageSubmissions(SubmissionOutbox(directory)) { api }
                val pending = relaunched.pending(session.identity, channel)!!
                assertNull(pending.rejection)
                h.route = { req ->
                    if (req.path?.endsWith("/submissions/${pending.id}") == true) jsonResponse(receipt(pending.id))
                    else projection()
                }
                assertEquals(message, relaunched.recover(session.identity, channel)!!.message.msgId)
                assertEquals(1, h.requests.count { it.method == "POST" && it.path?.endsWith("/messages") == true })
            }
        }
    }

    @Test fun typedConsentRefusalNeverGrantsConsentAutomatically() = runBlocking {
        AuthTestHarness(temporary.newFolder()).use { h ->
            val session = h.login()
            val api = Retrofit.Builder().baseUrl(h.base).client(h.protectedClient(session))
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType())).build().create(CheersApi::class.java)
            val repository = MessageSubmissions(SubmissionOutbox(temporary.newFolder())) { api }
            h.route = { jsonResponse("""{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","ai_disclosures":[{"bot_id":"bot","bot_name":"Helper","provider_name":"Provider","policy_version":"2"}],"future":true}}""", 428) }
            val error = failure { repository.send(session.identity, channel, SendMessageRequest("Hello"), "Hello") } as SubmissionFailure
            assertEquals("AI_CONSENT_REQUIRED", error.code)
            assertEquals("Provider", error.envelope.error.aiDisclosuresList.single().providerName)
            failure { repository.recover(session.identity, channel) }
            assertEquals(1, h.requests.count { it.path?.endsWith("/messages") == true })
            assertFalse(h.requests.any { it.path?.contains("ai-consent") == true })
            h.route = { req ->
                assertEquals("/api/v1/channels/$channel/bots/bot/ai-consent", req.path)
                assertEquals("""{"policy_version":"2"}""", req.body.readUtf8())
                jsonResponse("""{"consented":true,"policy_version":"2"}""")
            }
            api.grantAiConsent(channel, "bot", ConsentGrant("2"))
            Unit
        }
    }

    @Test fun authAllowsV2ButRejectsOtherMountsOriginsAndStaleLogin() = runBlocking {
        AuthTestHarness(temporary.newFolder()).use { h ->
            val session = h.login()
            val client = h.protectedClient(session)
            h.route = { jsonResponse("{}") }
            client.newCall(Request.Builder().url(h.server.url("/api/v2/channels/$channel/submissions/id")).build()).execute().use {
                assertEquals(200, it.code)
            }
            val count = h.requests.size
            assertTrue(failure { client.newCall(Request.Builder().url(h.server.url("/other/api/v2/channels")).build()).execute().close() } is IOException)
            assertTrue(failure { client.newCall(Request.Builder().url("http://example.invalid/api/v2/channels").build()).execute().close() } is IOException)
            assertEquals(count, h.requests.size)
            h.route = { loginResponse() }; h.login()
            val before = h.requests.size
            assertTrue(failure { client.newCall(Request.Builder().url(h.server.url("/api/v2/channels")).build()).execute().close() } is IOException)
            assertEquals(before, h.requests.size)
        }
    }

    @Test fun rejectedWriteRefreshesThenLooksUpReceiptWithoutHiddenReplay() = runBlocking {
        AuthTestHarness(temporary.newFolder()).use { h ->
            val session = h.login()
            val api = Retrofit.Builder().baseUrl(h.base).client(h.protectedClient(session))
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType())).build().create(CheersApi::class.java)
            val repository = MessageSubmissions(SubmissionOutbox(temporary.newFolder())) { api }
            var id = ""
            h.route = { req -> when {
                req.path?.endsWith("/auth/refresh") == true -> loginResponse(token = "access-2", refresh = "refresh-2")
                req.method == "POST" && req.path?.endsWith("/messages") == true -> {
                    assertEquals("Bearer access-1", req.getHeader("Authorization"))
                    val payload = ProtoJson.parse(req.body.readUtf8(), com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()) as com.cheers.contracts.chat.v2.SendMessageRequest
                    id = payload.submissionId
                    jsonResponse("""{"error":{"code":"UNAUTHENTICATED","message":"Refresh required"}}""", 401)
                }
                req.path?.contains("/submissions/") == true -> {
                    assertEquals("Bearer access-2", req.getHeader("Authorization"))
                    jsonResponse(receipt(id))
                }
                else -> projection()
            } }
            assertEquals(message, repository.send(session.identity, channel, SendMessageRequest("Hello"), "Hello").message.msgId)
            val flow = h.requests.drop(1)
            assertEquals(listOf("POST", "POST", "GET", "GET"), flow.map { it.method })
            assertTrue(flow[1].path!!.endsWith("/auth/refresh"))
            assertTrue(flow[2].path!!.contains("/submissions/$id"))
            assertEquals(1, flow.count { it.method == "POST" && it.path?.endsWith("/messages") == true })
        }
    }

    @Test fun scopesCanonicalizeServerAndRejectEmbeddedCredentials() {
        val repository = MessageSubmissions(SubmissionOutbox(temporary.newFolder())) { error("No network") }
        val a = SessionIdentity("https://EXAMPLE.com:443/api/v1/", "viewer", "first")
        val b = SessionIdentity("https://example.com/api/v1/", "viewer", "second")
        assertEquals(repository.scope(a, channel), repository.scope(b, channel))
        try { repository.scope(a.copy(serverUrl = "https://user:password@example.com/api/v1/"), channel); fail() }
        catch (_: IllegalArgumentException) { }
    }
}
