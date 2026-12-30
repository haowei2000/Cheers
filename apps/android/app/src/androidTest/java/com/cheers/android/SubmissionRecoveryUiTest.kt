package com.cheers.android

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.test.core.app.ApplicationProvider
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.cheers.android.data.Session
import com.cheers.android.di.AppContainer
import com.cheers.android.di.SessionState
import com.cheers.android.ui.chat.ChatScreen
import com.cheers.android.ui.CheersApp
import com.cheers.android.ui.components.ProvideResponsivePresentationLevel
import com.cheers.android.ui.theme.CheersTheme
import java.util.Collections
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Actual Compose screen, ViewModel, Keystore/DataStore and disk outbox.
 * Three controlled HTTP cases plus one isolated real-Gateway acceptance case.
 * Emulator evidence does not establish physical-device or real-provider parity.
 */
@RunWith(AndroidJUnit4::class)
class SubmissionRecoveryUiTest {
    @get:Rule val ui = createComposeRule()
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val server = MockWebServer()
    private val channel = UUID.randomUUID().toString()
    private val message = UUID.randomUUID().toString()
    private val bot = UUID.randomUUID().toString()
    private val bodies = Collections.synchronizedList(mutableListOf<String>())
    private val sessionId = UUID.randomUUID().toString()
    private val grants = AtomicInteger()
    private val release = CountDownLatch(1)
    @Volatile private var mode = "delayed"
    @Volatile private var accepted = false
    private lateinit var container: AppContainer
    private var owner = newOwner()
    private var mountedContainer by mutableStateOf<AppContainer?>(null)
    private var generation by mutableStateOf(0)
    private var mounted = false

    private fun newOwner() = object : ViewModelStoreOwner {
        override val viewModelStore = ViewModelStore()
    }
    private fun response(code: Int = 200, json: String) = MockResponse()
        .setResponseCode(code).setHeader("Content-Type", "application/json").setBody(json)
    private fun receipt(): String {
        val id = JSONObject(bodies.last()).getString("submission_id")
        return """{"submission_id":"$id","message_id":"$message","submission_status":"COMMITTED","accepted_at":"2026-12-28T00:00:00Z"}"""
    }

    @Before fun prepare() {
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.requestUrl!!.encodedPath
                if (path.endsWith("/workspaces/personal")) return response(json = """{"workspace_id":"home","name":"Home"}""")
                if (path.endsWith("/workspaces")) return response(json = """[{"workspace_id":"team","name":"Team"}]""")
                if (path.endsWith("/channels/dm")) return response(json = """[{"channel_id":"direct","peer_name":"Alice"}]""")
                if (path.endsWith("/channels")) return response(json = if (request.requestUrl!!.queryParameter("workspace_id") == "team")
                    """[{"channel_id":"$channel","name":"Design"}]""" else "[]")
                if (path.endsWith("/latest-messages")) return response(json = """{"messages":[{"msg_id":"$message","channel_id":"$channel","content":"Prototype","channel_seq":1}]}""")
                if (path.endsWith("/notification-preferences")) return response(json = """{"channel_ids":[]}""")
                if (path.endsWith("/notifications") || path.endsWith("/auth/sessions") ||
                    path.endsWith("/friends/requests") || path.endsWith("/friends/blocks") || path.endsWith("/friends")) return response(json = "[]")
                if (path.endsWith("/bots")) return response(json = """[{"bot_id":"$bot","display_name":"Helper"}]""")
                if (path.endsWith("/fleet/hosts")) return response(json = """{"hosts":[]}""")
                if (path.endsWith("/ai-disclosures")) return response(json =
                    """[{"bot_id":"$bot","bot_name":"Fixture","provider_name":"Local provider","policy_version":"2"}]""")
                if (path.endsWith("/ai-consent")) {
                    if (mode == "stale") {
                        mode = "newPolicy"
                        return response(409, """{"detail":"AI disclosure changed"}""")
                    }
                    if (mode == "newPolicy") check(JSONObject(request.body.readUtf8()).getString("policy_version") == "2")
                    grants.incrementAndGet()
                    mode = if (mode == "change") "policy2" else "committed"
                    return response(json = """{"consented":true}""")
                }
                if (request.method == "POST" && path == "/api/v2/channels/$channel/messages") {
                    bodies.add(request.body.readUtf8())
                    if (mode in setOf("consent", "change", "policy2", "stale")) return response(428, """{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","ai_disclosures":[{"bot_id":"$bot","bot_name":"Fixture","provider_name":"Local provider","policy_version":"${if (mode == "policy2") 2 else 1}"}]}}""")
                    accepted = true
                    if (mode == "offline") return response(503, """{"error":{"code":"UNAVAILABLE","message":"Offline"}}""")
                    if (mode == "delayed") check(release.await(20, TimeUnit.SECONDS))
                    return response(201, receipt())
                }
                if (path.contains("/submissions/")) {
                    if (mode == "offline") return response(503, """{"error":{"code":"UNAVAILABLE","message":"Offline"}}""")
                    return if (accepted) response(json = receipt()) else response(404, """{"error":{"code":"SUBMISSION_UNKNOWN","message":"Unknown"}}""")
                }
                if (mode == "search" && path.endsWith("/messages")) {
                    val query = request.requestUrl!!.queryParameter("query")
                    return response(json = if (query == null || query == "hello")
                        """{"messages":[{"msg_id":"$message","channel_id":"$channel","sender_name":"Alice","content":"hello world","channel_seq":1}]}"""
                        else """{"messages":[]}""")
                }
                if (path.endsWith("/messages/$message")) return response(json = """{"msg_id":"$message","channel_id":"$channel","sender_type":"user","sender_id":"viewer","content":"Original","channel_seq":1}""")
                if (path.endsWith("/messages")) return response(json = """{"messages":[],"meta":{}}""")
                if (path.endsWith("/members")) return response(json = """[{"member_id":"$bot","member_type":"bot","display_name":"Helper"}]""")
                if (path.endsWith("/bots/$bot/sessions")) return response(json = """{"sessions":[{"session_id":"$sessionId","role":"primary","is_primary":true}]}""")
                if (path == "/ws") return MockResponse().setResponseCode(404)
                return response(json = "{}")
            }
        }
        server.start()
        container = AppContainer(context)
        runBlocking {
            val epoch = container.sessionStore.beginLogin()
            val expected = Session(
                serverUrl = server.url("/api/v1/").toString(), token = "fixture-access",
                userId = "viewer", displayName = "Viewer", role = "member", loginName = "viewer",
                loginEpoch = epoch, refreshToken = "fixture-refresh", accessTokenExpiresAtMillis = Long.MAX_VALUE,
            )
            check(container.sessionStore.saveLoginIfCurrent(epoch, expected))
            withTimeout(10_000) {
                container.sessionState.first { (it as? SessionState.LoggedIn)?.session?.identity == expected.identity }
            }
        }
        mountedContainer = container
    }

    private fun show(targetChannel: String = channel) {
        mounted = true
        ui.setContent {
            val active = mountedContainer!!
            key(generation) {
                CompositionLocalProvider(LocalViewModelStoreOwner provides owner) {
                    CheersTheme { ProvideResponsivePresentationLevel {
                        ChatScreen(active, targetChannel, "Recovery", false, {})
                    } }
                }
            }
        }
        ui.waitUntil(10_000) { ui.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().size == 1 }
    }
    private fun type(value: String) = ui.onNode(hasSetTextAction()).performTextReplacement(value)
    private fun send() {
        ui.waitUntil(10_000) { runCatching { ui.onNodeWithContentDescription("Send").assertIsEnabled(); true }.getOrDefault(false) }
        ui.onNodeWithContentDescription("Send").performClick()
    }
    private fun waitForCheck() = ui.waitUntil(10_000) {
        ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isNotEmpty()
    }
    private fun capture(name: String) {
        // Gradle collects this directory before uninstalling the test app.
        val supplied = InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")
        val folder = supplied?.let(::File) ?: File(context.externalMediaDirs.first(), "additional_test_output")
        check(folder.isDirectory || folder.mkdirs())
        File(folder, "$name.png").outputStream().use { output ->
            check(ui.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, output))
        }
    }
    private fun reopenWithFreshOutbox() {
        val expected = requireNotNull(container.currentSessionOrNull()).identity
        val next = AppContainer(context)
        runBlocking { withTimeout(10_000) {
            next.sessionState.first { (it as? SessionState.LoggedIn)?.session?.identity == expected }
        } }
        ui.runOnIdle {
            owner.viewModelStore.clear(); owner = newOwner()
            container.appScope.cancel(); container = next
            mountedContainer = next; generation++
        }
    }

    @After fun finish() {
        release.countDown()
        if (mounted) ui.runOnIdle { owner.viewModelStore.clear() }
        if (::container.isInitialized) container.appScope.cancel()
        server.shutdown()
    }

    @Test fun shellScopesPreviewsAndRestoresSearchAfterChat() {
        mounted = true
        ui.setContent { CheersTheme { CheersApp(container) } }
        fun await(text: String) = ui.waitUntil(10_000) {
            ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        }
        await("Prototype")
        ui.onNodeWithText("Alice").assertExists()
        capture("chats-all")
        ui.onNodeWithText("Team").performClick()
        ui.onNodeWithText("Alice").assertDoesNotExist()
        type("proto")
        ui.onNodeWithText("Design").performClick()
        await("#Design")
        ui.onNodeWithContentDescription("Back").performClick()
        await("Clear")
        ui.onNode(hasSetTextAction()).assertTextEquals("proto")
        ui.onNodeWithText("Clear").performClick()
        ui.onNodeWithText("Personal").performClick()
        ui.onNodeWithText("Alice").assertExists()
        ui.onNodeWithText("Design").assertDoesNotExist()
        ui.onNodeWithText("Fleet").performClick()
        await("Helper")
        ui.onNodeWithText("Friends").performClick()
        await("Find people")
        ui.onNodeWithText("Activity").performClick()
        await("No activity")
        ui.onNodeWithText("Settings").performClick()
        await("PROFILE")
        ui.onNodeWithText("Viewer").assertExists()
    }

    @Test fun activityRecreationKeepsDraftAndContext() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ui.waitUntil(10_000) { ui.onAllNodesWithText("Design").fetchSemanticsNodes().isNotEmpty() }
            ui.onNodeWithText("Design").performClick()
            ui.waitUntil(10_000) { ui.onAllNodesWithText("Message #Design").fetchSemanticsNodes().isNotEmpty() }
            type("Activity draft")
            ui.onNodeWithContentDescription("Message options").performClick()
            ui.onNodeWithText("Context").performClick()
            ui.onNodeWithText("Plan").performClick()
            scenario.recreate()
            ui.waitUntil(10_000) { ui.onAllNodesWithText("Plan ×").fetchSemanticsNodes().isNotEmpty() }
            ui.onNode(hasSetTextAction()).assertTextEquals("Activity draft")
            assertEquals(0, bodies.size)
        }
    }

    @Test fun searchAndMembersPreserveTheConversationDraft() {
        mode = "search"
        show(); type("Draft")
        ui.onNodeWithContentDescription("Channel options").performClick()
        ui.onNodeWithText("Members").performClick()
        ui.onNodeWithText("Helper").assertExists()
        ui.onNodeWithText("Close").performClick()
        ui.onNodeWithContentDescription("Search messages").performClick()
        val inDialog = hasAnyAncestor(isDialog())
        ui.onNode(hasSetTextAction() and inDialog).performTextReplacement("hello")
        val result = hasText("hello world") and inDialog
        ui.waitUntil(10_000) { ui.onAllNodes(result).fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(result).performClick()
        ui.onNode(hasSetTextAction()).assertTextEquals("Draft")
        assertEquals(0, bodies.size)
    }

    @Test fun changedLoginDoesNotAdoptAnEarlierReceipt() {
        show(); type("Original"); send()
        ui.waitUntil(10_000) { bodies.size == 1 }
        val previous = requireNotNull(container.currentSessionOrNull())
        runBlocking {
            val epoch = container.sessionStore.beginLogin()
            val next = previous.copy(userId = "second", loginEpoch = epoch)
            check(container.sessionStore.saveLoginIfCurrent(epoch, next))
            withTimeout(10_000) {
                container.sessionState.first { (it as? SessionState.LoggedIn)?.session?.identity == next.identity }
            }
        }
        release.countDown()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Original").fetchSemanticsNodes().size == 1 &&
            runCatching { ui.onNodeWithContentDescription("Send").assertIsEnabled(); true }.getOrDefault(false) }
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        reopenWithFreshOutbox()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Message Recovery").fetchSemanticsNodes().isNotEmpty() }
        type("Second account")
        ui.onNodeWithText("Original").assertDoesNotExist()
        ui.onNode(hasSetTextAction()).assertTextEquals("Second account")
        assertEquals(1, bodies.size)
    }

    @Test fun mentionAndReplyReachTheSavedRequest() {
        mode = "committed"
        show(); type("Original"); send()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Original").fetchSemanticsNodes().size == 1 &&
            ui.onAllNodesWithText("Message Recovery").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Original").performClick()
        ui.onNodeWithText("Reply").performClick()
        ui.onNodeWithContentDescription("Mention").performClick()
        ui.onNodeWithText("@Helper").performClick()
        send()
        ui.waitUntil(10_000) { bodies.size == 2 }
        val value = JSONObject(bodies.last())
        assertEquals(message, value.getString("reply_to_msg_id"))
        assertEquals(bot, value.getJSONArray("mention_ids").getString(0))
    }

    @Test fun delayedReceiptPreservesLaterText() {
        show(); type("Original"); send()
        ui.waitUntil(10_000) { bodies.size == 1 }
        type("Later instruction"); release.countDown()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Original").fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasSetTextAction()).assertTextEquals("Later instruction")
        assertEquals(1, bodies.size)
        capture("submission-delayed-receipt")
    }

    @Test fun delayedReceiptKeepsNewSelectionAndRetypedText() {
        show()
        ui.onNodeWithContentDescription("Message options").performClick()
        ui.onNodeWithText("Session").performClick()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Helper · Primary").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Helper · Primary").performClick()
        ui.onNodeWithContentDescription("Message options").performClick()
        ui.onNodeWithText("Context").performClick()
        ui.onNodeWithText("Plan").performClick()
        type("Original"); send()
        ui.waitUntil(10_000) { bodies.size == 1 }
        val payload = JSONObject(bodies.single())
        assertEquals(sessionId, payload.getString("session_id"))
        assertEquals("channel.plan.read", payload.getJSONArray("context_refs").getJSONObject(0).getJSONObject("read").getString("verb"))
        type("Later"); type("Original")
        ui.onNodeWithContentDescription("Message options").performClick()
        ui.onNodeWithText("Context").performClick()
        ui.onNodeWithText("Cost").performClick()
        release.countDown()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Plan ×").fetchSemanticsNodes().isEmpty() }
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        ui.onNodeWithText("Cost ×").assertExists()
        ui.onNodeWithText("Helper · Primary ×").assertExists()
        assertEquals(1, bodies.size)
        capture("submission-session-context")
    }

    @Test fun identicalRetryAcknowledgesOnlyTheOriginalEdit() {
        mode = "offline"
        show()
        type("Original")
        send()
        waitForCheck()
        val original = bodies.single()
        type("Later")
        type("Original")
        mode = "committed"
        send()
        ui.waitUntil(10_000) {
            ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() &&
                ui.onAllNodesWithText("Original").fetchSemanticsNodes().size >= 2
        }
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        assertEquals(listOf(original), bodies.toList())
    }

    @Test fun freshScreenRecoversDiskIntentWithoutAnotherPost() {
        mode = "offline"; show(); type("Original"); send(); waitForCheck()
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        val original = bodies.single()
        mode = "committed"; reopenWithFreshOutbox()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Original").fetchSemanticsNodes().isNotEmpty() && ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() }
        ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
        assertEquals(listOf(original), bodies.toList())
        capture("submission-fresh-screen-recovery")
    }

    @Test fun cancelledConsentDoesNotGrantAndReviewedRetryKeepsBytes() {
        mode = "consent"; show(); type("Original"); send()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Share this conversation with AI?").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Cancel").performClick()
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        assertEquals(0, grants.get()); assertEquals(1, bodies.size)
        ui.onNodeWithText("Check send").performClick()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Allow and retry").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Allow and retry").performClick()
        ui.waitUntil(10_000) { bodies.size == 2 && ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() }
        ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
        assertEquals(1, grants.get()); assertEquals(bodies[0], bodies[1])
        capture("submission-consent-retry")
    }

    @Test fun grantConflictRefreshesPolicyBeforeAnyRetry() {
        mode = "stale"; show(); type("Original"); send()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Policy: 1").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Allow and retry").performClick()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Policy: 2").fetchSemanticsNodes().isNotEmpty() }
        assertEquals(1, bodies.size)
        assertEquals(0, grants.get())
        ui.onNodeWithText("Allow and retry").performClick()
        ui.waitUntil(10_000) { bodies.size == 2 && ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() }
        assertEquals(1, grants.get())
        assertEquals(bodies[0], bodies[1])
    }

    @Test fun changedPolicyRequiresNewReview() {
        mode = "change"; show(); type("Original"); send()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Policy: 1").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Allow and retry").performClick()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Policy: 2").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Cancel").performClick()
        assertEquals(1, grants.get())
        assertEquals(2, bodies.size)
        assertEquals(bodies[0], bodies[1])
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
    }

    @Test fun realGatewayRecoversOneCommittedSendAndAgentResult() {
        val args = InstrumentationRegistry.getArguments()
        fun required(name: String) = requireNotNull(args.getString("cheers.$name")) { "Run with the native_submissions_e2e Gateway fixture: missing $name" }
        val root = required("gateway")
        OkHttpClient().newCall(Request.Builder().url("$root/__native_test/client_ready")
            .post("".toRequestBody()).build()).execute().use { assertEquals(200, it.code) }
        val target = required("channel")
        val next = AppContainer(context)
        runBlocking {
            val epoch = next.sessionStore.beginLogin()
            val expected = Session(
                serverUrl = "$root/api/v1/", token = required("token"), userId = required("user"),
                displayName = "Native viewer", role = "member", loginName = "native-fixture",
                loginEpoch = epoch, refreshToken = required("refresh"), accessTokenExpiresAtMillis = Long.MAX_VALUE,
            )
            check(next.sessionStore.saveLoginIfCurrent(epoch, expected))
            withTimeout(10_000) {
                next.sessionState.first { (it as? SessionState.LoggedIn)?.session?.identity == expected.identity }
            }
        }
        container.appScope.cancel(); container = next; mountedContainer = next
        show(target); type("Original"); send(); waitForCheck()
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        OkHttpClient().newCall(Request.Builder().url("$root/__native_test/release_receipt")
            .post("".toRequestBody()).build()).execute().use { assertEquals(200, it.code) }
        ui.onNodeWithText("Check send").performClick()
        ui.waitUntil(15_000) { ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() }
        ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
        reopenWithFreshOutbox()
        ui.waitUntil(20_000) { ui.onAllNodesWithText("Browser Agent result").fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
        capture("native-gateway-recovery")
    }
}
