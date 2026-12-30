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
    private val bot = UUID.randomUUID().toString()
    private val bodies = Collections.synchronizedList(mutableListOf<String>())
    private val grants = AtomicInteger()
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
                if (mode == "targets") {
                    when {
                        path.endsWith("/members") -> return response(json =
                            """[{"member_id":"$bot","member_type":"bot","display_name":"Assistant"}]""")
                        path.endsWith("/sessions") && sessionList == "offline" -> return response(503, "{}")
                        path.endsWith("/sessions") && sessionList == "detached" -> return response(json = """{"sessions":[]}""")
                        path.endsWith("/sessions") -> return response(json =
                            """{"sessions":[{"session_id":"aaaaaaaa-0000-4000-8000-000000000001","role":"other","status":"idle"},{"session_id":"bbbbbbbb-0000-4000-8000-000000000002","role":"primary","is_primary":true}]}""")
                        path.endsWith("/messages") && request.method == "GET" -> {
                            val rows = (1..60).joinToString(",") {
                                """{"msg_id":"row-$it","channel_id":"$channel","channel_seq":$it,"sender_type":"bot","sender_id":"$bot","content":"History $it"}"""
                            }
                            return response(json = """{"messages":[$rows],"meta":{}}""")
                        }
                    }
                }
                if (path.endsWith("/ai-consent")) {
                    grants.incrementAndGet(); mode = "committed"
                    return response(json = """{"consented":true}""")
                }
                if (request.method == "POST" && path == "/api/v2/channels/$channel/messages") {
                    bodies.add(request.body.readUtf8())
                    if (mode == "consent") return response(428, """{"error":{"code":"AI_CONSENT_REQUIRED","message":"Review sharing","ai_disclosures":[{"bot_id":"$bot","bot_name":"Fixture","provider_name":"Local provider","policy_version":"1"}]}}""")
                    accepted = true
                    if (mode == "offline") return response(503, """{"error":{"code":"UNAVAILABLE","message":"Offline"}}""")
                    if (mode == "delayed") check(release.await(20, TimeUnit.SECONDS))
                    return response(201, receipt())
                }
                if (path.contains("/submissions/")) {
                    if (mode == "offline") return response(503, """{"error":{"code":"UNAVAILABLE","message":"Offline"}}""")
                    return if (accepted) response(json = receipt()) else response(404, """{"error":{"code":"SUBMISSION_UNKNOWN","message":"Unknown"}}""")
                }
                if (path.endsWith("/messages/$message")) return response(json = """{"msg_id":"$message","channel_id":"$channel","sender_type":"user","sender_id":"viewer","content":"Original","channel_seq":1}""")
                if (path.endsWith("/messages")) return response(json = """{"messages":[],"meta":{}}""")
                if (path.endsWith("/members")) return response(json = "[]")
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

    private fun tap(label: String) {
        ui.waitUntil(10_000) { ui.onAllNodesWithText(label).fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText(label).performClick()
    }

    @Test fun unavailableTargetRequiresExplicitReselection() {
        mode = "targets"
        show()
        type("Original")
        tap("Session: Auto")
        tap("other · aaaaaaaa")
        sessionList = "offline"
        tap("Session: Assistant / other · aaaaaaaa")
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Retry loading sessions").fetchSemanticsNodes().isNotEmpty() }
        sessionList = "detached"
        tap("Retry loading sessions")
        ui.waitUntil(10_000) { ui.onAllNodesWithText("Unavailable. Choose another session or Auto.").fetchSemanticsNodes().isNotEmpty() }
        tap("Cancel")
        ui.onNodeWithContentDescription("Send").assertIsNotEnabled()
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        tap("Session: Assistant / other · aaaaaaaa")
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
        fun positions() = (31..33).map { index ->
            ui.onNodeWithText("History $index").fetchSemanticsNode().boundsInRoot.top
        }
        val before = positions()
        assertTrue(before.zipWithNext().all { (a, b) -> a < b })
        tap("Session: Auto")
        tap("other · aaaaaaaa")
        ui.onNode(hasSetTextAction()).assertTextEquals("Original")
        assertEquals(before, positions())
        tap("Session: Assistant / other · aaaaaaaa")
        tap("Auto")
        assertEquals(before, positions())
        tap("Session: Auto")
        tap("other · aaaaaaaa")
        send()
        ui.waitUntil(10_000) { bodies.isNotEmpty() }
        assertEquals("aaaaaaaa-0000-4000-8000-000000000001", JSONObject(bodies.single()).getString("session_id"))
    }

    @Test fun autoAfterSelectionOmitsSession() {
        mode = "targets"
        show()
        tap("Session: Auto")
        tap("other · aaaaaaaa")
        tap("Session: Assistant / other · aaaaaaaa")
        tap("Auto")
        type("D-043.5 admitted Auto target B")
        send()
        ui.waitUntil(10_000) { bodies.isNotEmpty() }
        val payload = bodies.single()
        assertTrue(!JSONObject(payload).has("session_id"))
        File(context.filesDir, "d043-auto.json").writeText(payload)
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

    @Test fun realGatewayRecoversOneCommittedSendAndAgentResult() {
        val args = InstrumentationRegistry.getArguments()
        fun required(name: String) = requireNotNull(args.getString("cheers.$name")) { "Run with the native_submissions_e2e Gateway fixture: missing $name" }
        val root = required("gateway")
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
