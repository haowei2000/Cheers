package com.cheers.android

import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.hasText
import androidx.test.core.app.ActivityScenario
import com.cheers.android.ui.CheersApp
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
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.cheers.android.data.Session
import com.cheers.android.di.AppContainer
import com.cheers.android.di.SessionState
import com.cheers.android.ui.chat.ChatScreen
import com.cheers.android.ui.chat.ChatViewModel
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
import org.junit.Assert.assertTrue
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
    private val sessionId = UUID.randomUUID().toString()
    private val bot = UUID.randomUUID().toString()
    private val bodies = Collections.synchronizedList(mutableListOf<String>())
    private val grants = AtomicInteger()
    private val versions = Collections.synchronizedList(mutableListOf<String>())
    private val phase get() = InstrumentationRegistry.getArguments().getString("cheers.processPhase")
    @Volatile private var policy = "1"
    private val release = CountDownLatch(1)
    @Volatile private var mode = "delayed"
    @Volatile private var accepted = false
    @Volatile private var sessionList = "available"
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
                if (mode == "targets" || mode == "held-target") {
                    when {
                        path.endsWith("/members") -> return response(json =
                            """[{"member_id":"$bot","member_type":"bot","display_name":"Assistant"}]""")
                        path.endsWith("/sessions") && sessionList == "offline" -> return response(503, "{}")
                        path.endsWith("/sessions") && sessionList == "detached" -> return response(json = """{"sessions":[]}""")
                        path.endsWith("/sessions") -> return response(json =
                            """{"sessions":[{"session_id":"aaaaaaaa-0000-4000-8000-000000000001","role":"other","status":"idle"},{"session_id":"bbbbbbbb-0000-4000-8000-000000000002","role":"primary","is_primary":true}]}""")
                        mode == "targets" && path.endsWith("/messages") && request.method == "GET" -> {
                            val rows = (1..60).joinToString(",") {
                                """{"msg_id":"row-$it","channel_id":"$channel","channel_seq":$it,"sender_type":"bot","sender_id":"$bot","content":"History $it"}"""
                            }
                            return response(json = """{"messages":[$rows],"meta":{}}""")
                        }
                    }
                }
                if (path.endsWith("/ai-disclosures")) return response(json =
                    """[{"bot_id":"$bot","bot_name":"Fixture","provider_name":"Local provider","policy_version":"$policy","data_use":"Review version $policy","consented":false}]""")
                if (path.endsWith("/ai-consent")) {
                    val requested = JSONObject(request.body.readUtf8()).getString("policy_version")
                    versions.add(requested)
                    if (mode == "grant-conflict" && policy == "1") policy = "2"
                    if (requested != policy) return response(409, """{"error":"AI disclosure changed"}""")
                    if (mode == "denied") return response(json = """{"consented":false,"policy_version":"$requested"}""")
                    grants.incrementAndGet()
                    if (mode == "changed" && policy == "1") policy = "2" else mode = "committed"
                    return response(json = """{"consented":true,"policy_version":"$requested"}""")
                }
                if (request.method == "POST" && path == "/api/v2/channels/$channel/messages") {
                    bodies.add(request.body.readUtf8())
                    if (mode == "late-refusal") check(release.await(20, TimeUnit.SECONDS))
                    if (mode in setOf("denied", "late-refusal", "consent", "changed", "grant-conflict")) return response(428, """{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","ai_disclosures":[{"bot_id":"$bot","bot_name":"Fixture","provider_name":"Local provider","policy_version":"$policy","data_use":"Review version $policy"}]}}""")
                    accepted = true
                    if (mode == "offline") return response(503, """{"error":{"code":"UNAVAILABLE","message":"Offline"}}""")
                    if (mode == "delayed" || mode == "held-target") check(release.await(20, TimeUnit.SECONDS))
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
        mountedContainer = container
        if (phase != "restore") login("viewer", server.url("/api/v1/").toString())
    }

    private fun login(user: String, base: String) {
        runBlocking {
            val epoch = container.sessionStore.beginLogin()
            val expected = Session(
                serverUrl = base, token = "fixture-access",
                userId = user, displayName = "Viewer", role = "member", loginName = user,
                loginEpoch = epoch, refreshToken = "fixture-refresh", accessTokenExpiresAtMillis = Long.MAX_VALUE,
            )
            check(container.sessionStore.saveLoginIfCurrent(epoch, expected))
            withTimeout(10_000) {
                container.sessionState.first { (it as? SessionState.LoggedIn)?.session?.identity == expected.identity }
            }
        }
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

    private fun openSessions() {
        ui.onNodeWithContentDescription("Message options").performClick()
        tap("Session")
    }

    private fun tap(label: String) {
        ui.waitUntil(10_000) { ui.onAllNodesWithText(label).fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText(label).performClick()
    }

    @Test fun unavailableTargetRequiresExplicitReselection() {
        mode = "targets"
        show()
        type("Original")
        openSessions()
        tap("Assistant · Session · 00000001")
        sessionList = "offline"
        openSessions()
        ui.waitUntil(10_000) { ui.onAllNodesWithContentDescription("Refresh").fetchSemanticsNodes().isNotEmpty() }
        sessionList = "detached"
        ui.onNodeWithContentDescription("Refresh").performClick()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Unavailable. Choose another session or Auto.").fetchSemanticsNodes().isNotEmpty() }
        tap("Dismiss")
        ui.onNodeWithContentDescription("Send").assertIsNotEnabled()
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        openSessions()
        tap("Auto")
        ui.onNodeWithContentDescription("Send").assertIsEnabled()
        assertTrue(bodies.isEmpty())
    }

    @Test fun sessionSelectionPreservesHistoryAndDraft() {
        mode = "targets"
        show()
        type("Original")
        ui.waitUntil(10_000) { ui.onAllNodesWithText("History 60").fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasScrollToIndexAction()).performScrollToIndex(26)
        // The picker can dismiss the keyboard. The reverse-layout timeline anchors
        // its scroll position to the list bottom, which moves with the IME inset.
        fun positions(): List<Float> {
            val bottom = ui.onNode(hasScrollToIndexAction()).fetchSemanticsNode().boundsInRoot.bottom
            return (31..33).map { index ->
                val row = ui.onNodeWithText("History $index").assertIsDisplayed()
                row.fetchSemanticsNode().boundsInRoot.top - bottom
            }
        }
        val before = positions()
        assertTrue(before.zipWithNext().all { (a, b) -> a < b })
        openSessions()
        tap("Assistant · Session · 00000001")
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        assertEquals(before, positions())
        openSessions()
        tap("Auto")
        assertEquals(before, positions())
        openSessions()
        tap("Assistant · Session · 00000001")
        send()
        ui.waitUntil(10_000) { bodies.isNotEmpty() }
        assertEquals("aaaaaaaa-0000-4000-8000-000000000001", JSONObject(bodies.single()).getString("session_id"))
    }

    @Test fun autoAfterSelectionOmitsSession() {
        mode = "targets"
        show()
        openSessions()
        tap("Assistant · Session · 00000001")
        openSessions()
        tap("Auto")
        type("D-043.5 admitted Auto target B")
        send()
        ui.waitUntil(10_000) { bodies.isNotEmpty() }
        val payload = bodies.single()
        assertTrue(!JSONObject(payload).has("session_id"))
        File(context.filesDir, "d043-auto.json").writeText(payload)
    }

    @Test fun lateReceiptPreservesLaterSessionSelection() {
        mode = "held-target"
        show(); type("Original"); send()
        ui.waitUntil(10_000) { bodies.size == 1 }
        type("Later instruction")
        openSessions()
        tap("Assistant · Session · 00000001")
        release.countDown()
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Original").fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasSetTextAction()).assertTextEquals("Later instruction")
        ui.onNodeWithText("Assistant · Session · 00000001 ×").assertExists()
        assertTrue(!JSONObject(bodies.single()).has("session_id"))
    }

    private fun switchWithPendingSend(changeServer: Boolean, refusal: Boolean) {
        mode = if (refusal) "late-refusal" else "delayed"
        show(); type("Original"); send()
        ui.waitUntil(10_000) { bodies.size == 1 }
        val oldOwner = owner
        val old = ui.runOnIdle { ViewModelProvider(oldOwner)[ChatViewModel::class.java] }
        val original = requireNotNull(container.currentSessionOrNull())
        val alternate = if (changeServer) MockWebServer().apply {
            dispatcher = server.dispatcher
            start()
        } else null
        try {
            login(if (changeServer) original.userId else "another-viewer",
                alternate?.url("/api/v1/")?.toString() ?: original.serverUrl)
            // Keep the old ViewModel alive until its HTTP operation has completed.
            ui.runOnIdle { owner = newOwner(); generation++ }
            ui.waitUntil(10_000) { ui.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().size == 1 }
            ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
            type("New private draft")
            release.countDown()
            ui.waitUntil(10_000) { !old.state.value.sending }
            ui.onNode(hasSetTextAction()).assertTextEquals("New private draft")
            ui.onNodeWithText("Original").assertDoesNotExist()
            ui.onNodeWithText("Allow and retry").assertDoesNotExist()
            ui.onNodeWithText("Check send").assertDoesNotExist()
            assertTrue(old.state.value.consentReview.isEmpty())
            assertEquals(1, bodies.size)
            assertEquals(0, grants.get())
        } finally {
            release.countDown()
            ui.runOnIdle { oldOwner.viewModelStore.clear() }
            alternate?.shutdown()
        }
    }

    @Test fun lateReceiptAfterAccountChange() = switchWithPendingSend(false, false)
    @Test fun lateReceiptAfterServerChange() = switchWithPendingSend(true, false)
    @Test fun lateRefusalAfterAccountChange() = switchWithPendingSend(false, true)
    @Test fun lateRefusalAfterServerChange() = switchWithPendingSend(true, true)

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

    @Test fun unconfirmedGrantCannotResend() {
        mode = "denied"
        show(); type("Original"); send()
        tap("Allow and retry")
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Sharing approval was not confirmed. Review the policy again.").fetchSemanticsNodes().isNotEmpty() }
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        assertEquals(1, bodies.size)
        assertEquals(0, grants.get())
    }

    private fun changedDisclosure(conflict: Boolean) {
        mode = if (conflict) "grant-conflict" else "changed"
        show(); type("Original"); send()
        fun review(version: String) {
            ui.waitUntil(10_000) { ui.onAllNodesWithText("Review version $version").fetchSemanticsNodes().isNotEmpty() }
            ui.onNodeWithText("Policy: $version").assertExists()
        }
        review("1")
        tap("Allow and retry")
        review("2")
        if (conflict) {
            tap("Cancel")
            reopenWithFreshOutbox()
            review("2")
        }
        assertEquals(listOf("1"), versions.toList())
        assertEquals(if (conflict) 0 else 1, grants.get())
        assertEquals(if (conflict) 1 else 2, bodies.size)
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        tap("Allow and retry")
        ui.waitUntil(10_000) { bodies.size == (if (conflict) 2 else 3) &&
            ui.onAllNodesWithText("Check send").fetchSemanticsNodes().isEmpty() }
        assertEquals(listOf("1", "2"), versions.toList())
        assertEquals(if (conflict) 1 else 2, grants.get())
        assertEquals(1, bodies.toSet().size)
        ui.onNode(hasSetTextAction()).assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("")))
    }

    @Test fun policyChangeAfterGrantNeedsFreshReview() = changedDisclosure(false)
    @Test fun conflictDuringGrantNeedsFreshReview() = changedDisclosure(true)

    @Test fun realGatewayRecoversOneCommittedSendAndAgentResult() {
        val args = InstrumentationRegistry.getArguments()
        fun required(name: String) = requireNotNull(args.getString("cheers.$name")) { "Run with the native_submissions_e2e Gateway fixture: missing $name" }
        val root = required("gateway")
        if (phase != "restore") OkHttpClient().newCall(Request.Builder().url("$root/__native_test/client_ready")
            .post("".toRequestBody()).build()).execute().use { assertEquals(200, it.code) }
        val target = required("channel")
        val checkpoint = File(context.filesDir, "recovery-$target.json")
        fun pending() = runBlocking {
            val identity = requireNotNull(container.currentSessionOrNull()).identity
            requireNotNull(container.messageSubmissions.pending(identity, target))
        }
        if (phase == "restore") {
            val saved = JSONObject(checkpoint.readText())
            check(saved.getInt("pid") != android.os.Process.myPid())
            runBlocking {
                withTimeout(10_000) {
                    container.sessionState.first { state ->
                        val session = (state as? SessionState.LoggedIn)?.session
                        session?.userId == required("user") && session.serverUrl == "$root/api/v1/"
                    }
                }
            }
            val recovered = pending()
            assertEquals(saved.getString("id"), recovered.id)
            assertEquals(saved.getString("request"), recovered.request)
            show(target); waitForCheck()
        } else {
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
            if (phase == "stop") {
                val saved = pending()
                assertEquals("Original", saved.draft)
                check(saved.receipt == null)
                checkpoint.writeText(JSONObject().put("pid", android.os.Process.myPid())
                    .put("id", saved.id).put("request", saved.request).toString())
                // Host stops only this instrumented test app after observing the checkpoint.
                check(release.await(30, TimeUnit.SECONDS)) { "Host did not stop the test process" }
            }
        }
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
        if (phase == "restore") check(checkpoint.delete())
    }
}
