package com.cheers.android.data

import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.MessageDto
import com.cheers.android.ui.chat.choice
import com.cheers.android.ui.approvalOptions
import com.cheers.android.ui.requestId
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import okhttp3.MediaType.Companion.toMediaType
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import retrofit2.Retrofit
import retrofit2.converter.kotlinx.serialization.asConverterFactory

class MobileApiTest {
    @get:Rule val folder = TemporaryFolder()

    @Test fun sessionOverridesAndAdvertisedValuesUseGatewayWireNames() {
        val sessions = Json.decodeFromString<com.cheers.android.data.api.SessionList>("""{"sessions":[
            {"session_id":"one","role":"primary","is_primary":true,"session_config":{"permission_mode":"review"}},
            {"session_id":"second-12345678","role":"other"},{"session_id":"second-87654321","role":"other"}]}""")
            .sessions.map { it.choice("bot", "Helper") }
        val controls = Json.decodeFromString<com.cheers.android.data.api.SessionControls>(
            """{"current_mode":"default","config_options":[{"id":"model","currentValue":"selected"}]}""")
        assertEquals("review", sessions.first().permissionMode ?: controls.mode)
        assertEquals("default", sessions.last().permissionMode ?: controls.mode)
        assertEquals("selected", controls.options!!.single().current)
        assertEquals(3, sessions.map { it.target.label }.distinct().size)
    }

    @Test fun listPreviewBatchUsesTheScopedApi() = runBlocking {
        AuthTestHarness(folder.newFolder()).use { h ->
            val base = h.server.url("/api/v1/").toString()
            val session = h.auth.login(base, "viewer", "password")
            val api = Retrofit.Builder().baseUrl(base).client(h.protectedClient(session))
                .addConverterFactory(h.json.asConverterFactory("application/json".toMediaType()))
                .validateEagerly(true).build().create(CheersApi::class.java)
            h.route = {
                assertEquals("/api/v1/channels/latest-messages", it.path)
                assertEquals("""{"channel_ids":["team","direct"]}""", it.body.readUtf8())
                jsonResponse("""{"messages":[{"msg_id":"test","channel_id":"team","content":"Prototype"}]}""")
            }
            assertEquals("Prototype", api.latestMessages(com.cheers.android.data.api.LatestMessagesRequest(listOf("team", "direct"))).messages.single().content)
        }
    }

    @Test fun onlyUniqueOptionsFromAnUnresolvedPermissionAreActionable() {
        val data = Json.parseToJsonElement("""{"request_id":"r","resolved":false,
            "options":[{"option_id":"one","name":"Allow once"},{"optionId":"two","kind":"reject"}]}""").jsonObject
        val message = MessageDto(msgId = "m", channelId = "c", msgType = "permission", contentData = data)
        assertEquals("r", message.requestId())
        assertEquals(mapOf("one" to "Allow once", "two" to "reject"), message.approvalOptions())
        assertNull(message.copy(isDeleted = true).requestId())
        assertNull(message.copy(msgType = "text").requestId())
        val duplicate = Json.parseToJsonElement("""{"options":[{"option_id":"one"},{"option_id":"one"}]}""").jsonObject
        assertTrue(message.copy(contentData = duplicate).approvalOptions().isEmpty())
    }
}
