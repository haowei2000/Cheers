package com.cheers.android.data.submissions

import com.cheers.contracts.ProtoJson
import com.cheers.contracts.chat.v2.ApiError
import com.cheers.contracts.chat.v2.ErrorEnvelope
import com.cheers.contracts.chat.v2.SendMessageRequest
import com.cheers.contracts.chat.v2.TextContent
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class SubmissionOutboxTest {
    @get:Rule val temporary = TemporaryFolder()
    private val scope = SubmissionScope("https://example.com/api/v1/", "viewer", "channel")
    private val messageId = "00000000-0000-4000-8000-000000000001"
    private val request = SendMessageRequest.newBuilder().setText(TextContent.newBuilder().setContent("Hello")).build()
    private fun error(code: String, status: Int) = SubmissionFailure(status, ErrorEnvelope.newBuilder()
        .setError(ApiError.newBuilder().setCode(code).setMessage(code)).build())
    private fun receipt(id: String) = """{"submission_id":"$id","message_id":"$messageId","submission_status":"COMMITTED","accepted_at":"2026-12-28T00:00:00Z","future_field":true}"""
    private class Transport(
        val post: suspend (PendingSubmission) -> String,
        val get: suspend (PendingSubmission) -> String,
    ) : SubmissionTransport {
        override suspend fun submit(pending: PendingSubmission) = post(pending)
        override suspend fun lookup(pending: PendingSubmission) = get(pending)
    }
    private suspend fun failure(block: suspend () -> Unit): Exception {
        try { block() } catch (e: Exception) { return e }
        error("Expected an error")
    }

    @Test fun diskRecoveryReconcilesOnlyOwnedInputAndPreservesScope() = runBlocking {
        val directory = temporary.newFolder()
        val outbox = SubmissionOutbox(directory)
        val ref = com.cheers.android.ui.chat.contextOptions(scope.channel).first()
        val original = ComposerDraft(text = "Hello", target = Target("bot", "session", "Helper"),
            reply = DraftReply("message", "Alice"), references = listOf(DraftReference(ref)),
            files = listOf(DraftFile("file", "notes.txt")))
        outbox.saveDraft(scope, original)
        val network = Transport({ throw IOException() }, { throw IOException() })
        failure { outbox.send(scope, original.request().toProto(), original.text, network, original) }
        val saved = outbox.pending(scope)!!
        val later = original.edit("").edit("Hello").copy(references = listOf(DraftReference(ref)),
            target = Target("other", "second", "Review"))
        outbox.saveDraft(scope, later)
        val reopened = SubmissionOutbox(directory)
        assertNull(reopened.draft(scope.copy(account = "other")))
        assertNull(reopened.draft(scope.copy(server = "https://other.example/")))
        assertNull(reopened.draft(scope.copy(channel = "other")))
        assertEquals(saved, reopened.pending(scope))
        reopened.recover(scope, Transport({ fail("duplicate POST"); "" }, { receipt(it.id) }))
        reopened.acknowledge(scope, saved.id)
        assertEquals(later.copy(reply = null, files = emptyList()), SubmissionOutbox(directory).draft(scope))
        reopened.eraseAccount(scope.server, scope.account)
        assertNull(reopened.draft(scope))
    }

    @Test fun cancelledConsentCannotBeBypassedByPressingSendAgain() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        var posts = 0
        val network = Transport({ posts++; throw error("AI_CONSENT_REQUIRED", 428) },
            { throw error("SUBMISSION_UNKNOWN", 404) })
        repeat(2) {
            val refusal = failure { outbox.send(scope, request, "Hello", network) }
            assertEquals("AI_CONSENT_REQUIRED", (refusal as SubmissionFailure).code)
        }
        assertEquals(1, posts)
    }

    @Test fun lostResponseRecoversSavedIdentityWithoutAnotherPost() = runBlocking {
        val directory = temporary.newFolder()
        val outbox = SubmissionOutbox(directory)
        var posts = 0
        val result = outbox.send(scope, request, " Hello ", Transport({ pending ->
            posts++
            assertEquals(pending, SubmissionOutbox(directory).pending(scope)) // Durable before POST.
            throw IOException("response lost")
        }, { receipt(it.id) }))
        assertEquals(1, posts)
        assertEquals(" Hello ", result.pending.draft)
        assertEquals(messageId, result.receipt.messageId)
        assertNotNull(SubmissionOutbox(directory).pending(scope)?.receipt)
    }

    @Test fun relaunchRetriesExactlyTheSavedBytesAfterUnknownLookup() = runBlocking {
        val directory = temporary.newFolder()
        val first = SubmissionOutbox(directory)
        val offline = Transport({ throw IOException("offline") }, { throw IOException("offline") })
        failure { first.send(scope, request, "Hello", offline) }
        val saved = first.pending(scope)!!
        val resumed = SubmissionOutbox(directory)
        var lookups = 0
        val result = resumed.recover(scope, Transport({ pending ->
            assertEquals(saved.request, pending.request); assertEquals(saved.id, pending.id)
            receipt(pending.id)
        }, { lookups++; throw error("SUBMISSION_UNKNOWN", 404) }))!!
        assertEquals(1, lookups)
        assertEquals(saved.id, result.pending.id)
        resumed.acknowledge(scope, result.pending.id)
        resumed.acknowledge(scope, result.pending.id) // Two materializers can observe the same commit.
        assertNull(resumed.pending(scope))
    }

    @Test fun cachedCommitIsNeverRepostedOrReclassifiedAsRejection() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        val committed = outbox.send(scope, request, "Hello", Transport({ receipt(it.id) }, { error("not expected") }))
        failure { outbox.recover(scope, Transport({ error("Must never POST a committed send") }, { throw error("SUBMISSION_UNKNOWN", 404) })) }
        assertEquals(committed.pending.receipt, outbox.pending(scope)?.receipt)
        failure { outbox.recover(scope, Transport({ error("Must never POST") }, { throw error("INVALID_ARGUMENT", 400) })) }
        assertNull(outbox.pending(scope)?.rejection)
        assertNotNull(outbox.pending(scope)?.receipt)
    }

    @Test fun unknownSendBlocksEditedDraftAndPreservesOriginal() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        val offline = Transport({ throw IOException() }, { throw IOException() })
        failure { outbox.send(scope, request, "Hello", offline) }
        val original = outbox.pending(scope)
        val edited = request.toBuilder().setText(TextContent.newBuilder().setContent("Edited")).build()
        assertTrue(failure { outbox.send(scope, edited, "Edited", offline) } is OutboxException)
        assertEquals(original, outbox.pending(scope))
    }

    @Test fun onlyProvenDomainRefusalsAllowReplacementAfterRestart() = runBlocking {
        val edited = request.toBuilder().setText(TextContent.newBuilder().setContent("Edited")).build()
        for ((status, code, editable) in listOf(
            Triple(409, "BOT_UNAVAILABLE", true), Triple(404, "REPLY_UNAVAILABLE", true),
            Triple(403, "REFERENCE_UNAVAILABLE", true), Triple(409, "CONFLICT", false),
            Triple(403, "PERMISSION_DENIED", false), Triple(404, "NOT_FOUND", false),
            Triple(400, "UNEXPECTED_RESPONSE", false), Triple(413, "UNEXPECTED_RESPONSE", false),
        )) {
            val directory = temporary.newFolder()
            val transport = Transport({ throw error(code, status) }, { receipt(it.id) })
            failure { SubmissionOutbox(directory).send(scope, request, "Hello", transport) }
            val restarted = SubmissionOutbox(directory)
            val original = restarted.pending(scope)!!
            assertEquals(editable, original.rejection != null)
            val success = Transport({ receipt(it.id) }, { receipt(it.id) })
            if (editable) {
                assertTrue(original.id != restarted.send(scope, edited, "Edited", success).pending.id)
            } else {
                assertTrue(failure { restarted.send(scope, edited, "Edited", success) } is OutboxException)
                assertEquals(original.id, restarted.recover(scope, success)!!.pending.id)
            }
        }
    }

    @Test fun definitiveRejectionRequiresReviewAndAllowsDeliberateEditedSend() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        var posts = 0
        val refused = Transport({ posts++; throw error("AI_CONSENT_REQUIRED", 428) }, { throw error("SUBMISSION_UNKNOWN", 404) })
        failure { outbox.send(scope, request, "Hello", refused) }
        val original = outbox.pending(scope)!!
        assertEquals(428, original.rejection?.status)
        failure { outbox.recover(scope, refused) }
        assertEquals(1, posts) // Opening a channel cannot repeat a refused write.
        failure { outbox.recover(scope, refused, reviewed = true) }
        assertEquals(2, posts)
        assertEquals(original.id, outbox.pending(scope)?.id)
        val edited = request.toBuilder().setText(TextContent.newBuilder().setContent("Edited")).build()
        val result = outbox.send(scope, edited, "Edited", Transport({ receipt(it.id) }, { error("not expected") }))
        assertNotEquals(original.id, result.pending.id)
    }

    @Test fun deletionAndExpirationNeedExplicitDismissalButConflictCannotBeDiscarded() = runBlocking {
        for (code in listOf("SUBMISSION_DELETED", "SUBMISSION_EXPIRED", "IDEMPOTENCY_CONFLICT")) {
            val outbox = SubmissionOutbox(temporary.newFolder())
            val stopped = Transport({ throw error(code, if (code == "IDEMPOTENCY_CONFLICT") 409 else 410) }, { error("not expected") })
            failure { outbox.send(scope, request, "Hello", stopped) }
            assertEquals(code, outbox.pending(scope)?.terminalCode)
            failure { outbox.recover(scope, stopped) }
            if (code == "IDEMPOTENCY_CONFLICT") {
                failure { outbox.dismissTerminal(scope) }
                assertNotNull(outbox.pending(scope))
            } else {
                outbox.dismissTerminal(scope)
                assertNull(outbox.pending(scope))
            }
        }
    }

    @Test fun concurrentActionIsBlockedAndCancellationKeepsDurableIntent() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        val started = CompletableDeferred<Unit>()
        val blocked = CompletableDeferred<String>()
        val network = Transport({ started.complete(Unit); blocked.await() }, { error("not expected") })
        val first = launch { outbox.send(scope, request, "Hello", network) }
        started.await()
        assertTrue(failure { outbox.send(scope, request, "Hello", network) } is OutboxException)
        first.cancelAndJoin()
        assertNotNull(outbox.pending(scope))
        val result = outbox.recover(scope, Transport({ error("not expected") }, { receipt(it.id) }))!!
        assertEquals(outbox.pending(scope)?.id, result.pending.id)
    }

    @Test fun accountErasureBlocksLateResponseAndOtherAccountsRemainIsolated() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        val other = scope.copy(account = "other")
        outbox.send(other, request, "Other", Transport({ receipt(it.id) }, { error("not expected") }))
        val started = CompletableDeferred<Unit>()
        val resume = CompletableDeferred<Unit>()
        val result = async {
            failure { outbox.send(scope, request, "Hello", Transport({ started.complete(Unit); resume.await(); receipt(it.id) }, { error("not expected") })) }
        }
        started.await()
        outbox.eraseAccount(scope.server, scope.account)
        resume.complete(Unit)
        result.await()
        assertNull(outbox.pending(scope))
        assertNotNull(outbox.pending(other))
        assertNull(outbox.pending(scope.copy(server = "https://different.example/api/v1/")))
    }

    @Test fun storageFailurePreventsAnyNetworkSubmission() = runBlocking {
        val file = temporary.newFile()
        val outbox = SubmissionOutbox(file)
        var networkCalls = 0
        failure { outbox.send(scope, request, "Hello", Transport({ networkCalls++; receipt(it.id) }, { networkCalls++; receipt(it.id) })) }
        assertEquals(0, networkCalls)
    }

    @Test fun wrongReceiptAndCorruptRecordCannotEraseIntent() = runBlocking {
        val directory = temporary.newFolder()
        val outbox = SubmissionOutbox(directory)
        failure { outbox.send(scope, request, "Hello", Transport({ receipt(SubmissionOutbox.uuidV7()) }, { error("not expected") })) }
        assertNotNull(outbox.pending(scope))
        val record = directory.walkTopDown().first { it.extension == "json" }
        record.writeText(record.readText().replace("\"version\":1", "\"version\":2"))
        failure { outbox.pending(scope) }
        assertTrue(record.exists())
    }

    @Test fun lateAcknowledgementCannotEraseNewSendAndUuidCarriesCorrectTime() = runBlocking {
        val outbox = SubmissionOutbox(temporary.newFolder())
        val network = Transport({ receipt(it.id) }, { receipt(it.id) })
        val first = outbox.send(scope, request, "Hello", network)
        outbox.acknowledge(scope, first.pending.id)
        val second = outbox.send(scope, request, "Hello", network)
        outbox.acknowledge(scope, first.pending.id)
        assertEquals(second.pending.id, outbox.pending(scope)?.id)
        failure { outbox.recover(scope, network, expectedID = first.pending.id) }
        assertEquals(second.pending.id, outbox.pending(scope)?.id)
        val now = 1798416000000L
        val id = UUID.fromString(SubmissionOutbox.uuidV7(now))
        assertEquals(7, id.version()); assertEquals(2, id.variant())
        assertEquals(now, id.mostSignificantBits ushr 16)
    }
}
