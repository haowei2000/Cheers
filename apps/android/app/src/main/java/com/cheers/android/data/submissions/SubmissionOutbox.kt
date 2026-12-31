package com.cheers.android.data.submissions

import com.cheers.contracts.ProtoJson
import com.cheers.contracts.chat.v2.ErrorEnvelope
import com.cheers.contracts.chat.v2.SendMessageRequest
import com.cheers.contracts.chat.v2.SubmissionReceipt
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.json.Json

@Serializable
data class SubmissionScope(val server: String, val account: String, val channel: String)

class SubmissionFailure(val status: Int, val envelope: ErrorEnvelope) : Exception(envelope.error.message) {
    val code: String get() = envelope.error.code
    val definitive: Boolean get() = when (code) {
        "", "UNEXPECTED_RESPONSE" -> false
        "BOT_UNAVAILABLE" -> status == 409
        "REPLY_UNAVAILABLE" -> status == 404
        "REFERENCE_UNAVAILABLE" -> status == 403
        else -> status in setOf(400, 413, 415, 422, 428)
    }
}
class OutboxException(message: String) : Exception(message)

@Serializable
data class SavedRejection(val status: Int, val envelope: String) {
    fun failure() = SubmissionFailure(status, ProtoJson.parseResponse(envelope, ErrorEnvelope.newBuilder()) as ErrorEnvelope)
}

@Serializable
data class PendingSubmission(
    val scope: SubmissionScope,
    val id: String,
    val request: String,
    val draft: String,
    val receipt: String? = null,
    val terminalCode: String? = null,
    val rejection: SavedRejection? = null,
    val version: Int = 1,
    val composer: ComposerDraft? = null,
)
data class CommittedSubmission(val pending: PendingSubmission, val receipt: SubmissionReceipt)

interface SubmissionTransport {
    suspend fun submit(pending: PendingSubmission): String
    suspend fun lookup(pending: PendingSubmission): String
}

/** Private, no-backup, account-scoped durable intent; never stores credentials. */
class SubmissionOutbox(private val directory: File) {
    private val json = Json { encodeDefaults = true; explicitNulls = false }
    private val mutex = Mutex()
    private val active = mutableSetOf<SubmissionScope>()
    private val erasedAccounts = mutableSetOf<String>()
    private fun hash(value: String) = MessageDigest.getInstance("SHA-256")
        .digest(value.toByteArray(Charsets.UTF_8)).joinToString("") { "%02x".format(it) }
    private fun partition(scope: SubmissionScope) = File(directory, hash(json.encodeToString(listOf(scope.server, scope.account))))
    private fun file(scope: SubmissionScope) = File(partition(scope), hash(scope.channel) + ".json")

    private fun read(scope: SubmissionScope): PendingSubmission? {
        val location = file(scope)
        if (!location.exists()) return null
        val saved = json.decodeFromString<PendingSubmission>(location.readText(Charsets.UTF_8))
        val request = ProtoJson.parse(saved.request, SendMessageRequest.newBuilder()) as SendMessageRequest
        check(saved.version == 1 && saved.scope == scope && canonicalUuid(saved.id) &&
            UUID.fromString(saved.id).version() == 7 && UUID.fromString(saved.id).variant() == 2 &&
            request.submissionId == saved.id && request.bodyCase != SendMessageRequest.BodyCase.BODY_NOT_SET) {
            "The saved send is inconsistent. Keep it for review."
        }
        saved.receipt?.let { receipt(it, saved) }
        // Older builds persisted synthetic proxy failures as refusals.
        return if (saved.rejection?.failure()?.definitive == false) saved.copy(rejection = null) else saved
    }
    private fun write(saved: PendingSubmission) =
        writeRecord(file(saved.scope), json.encodeToString(saved))

    private fun draftFile(scope: SubmissionScope) = File(partition(scope), hash(scope.channel) + ".draft")

    private fun readDraft(scope: SubmissionScope): ComposerDraft? =
        draftFile(scope).takeIf { it.exists() }?.let { json.decodeFromString<ComposerDraft>(it.readText()) }

    suspend fun draft(scope: SubmissionScope) = disk { readDraft(scope) }

    suspend fun saveDraft(scope: SubmissionScope, draft: ComposerDraft) = disk {
        writeRecord(draftFile(scope), json.encodeToString(draft))
    }

    private fun writeRecord(location: File, contents: String) {
        val parent = location.parentFile!!
        check(parent.name !in erasedAccounts) { "The account was deleted. Pending sends cannot resume." }
        check(parent.mkdirs() || parent.isDirectory) { "Could not save this send on the device." }
        val temporary = File.createTempFile("pending-", ".tmp", parent)
        try {
            check(temporary.setReadable(false, false) && temporary.setWritable(false, false) &&
                temporary.setReadable(true, true) && temporary.setWritable(true, true)) { "Could not protect this send on the device." }
            FileOutputStream(temporary).use { output ->
                output.write(contents.toByteArray(Charsets.UTF_8)); output.fd.sync()
            }
            Files.move(temporary.toPath(), location.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        } finally { temporary.delete() }
    }
    private suspend fun <T> disk(block: () -> T): T = withContext(Dispatchers.IO) { mutex.withLock { block() } }
    suspend fun pending(scope: SubmissionScope): PendingSubmission? = disk { read(scope) }
    suspend fun eraseAccount(server: String, account: String) = disk {
        val parent = partition(SubmissionScope(server, account, ""))
        erasedAccounts += parent.name
        check(!parent.exists() || parent.deleteRecursively()) { "Could not erase local pending sends." }
    }
    suspend fun acknowledge(scope: SubmissionScope, id: String) = disk {
        val saved = read(scope) ?: return@disk
        // Another caller may already have materialized/acknowledged this exact
        // commit. Never erase a later send that now owns the channel slot.
        if (saved.id != id) return@disk
        check(saved.receipt != null) { "A send needs a committed receipt before acknowledgement." }
        saved.composer?.let { sent ->
            readDraft(scope)?.let { current ->
                writeRecord(draftFile(scope), json.encodeToString(current.confirmed(sent)))
            }
        }
        check(file(scope).delete()) { "Could not finish saving the send result." }
    }
    suspend fun dismissTerminal(scope: SubmissionScope) = disk {
        check(scope !in active) { "The send is still being checked." }
        val saved = read(scope) ?: return@disk
        check(saved.terminalCode in setOf("SUBMISSION_DELETED", "SUBMISSION_EXPIRED")) { "The send is still unconfirmed." }
        check(file(scope).delete()) { "Could not dismiss this send." }
    }
    private suspend fun <T> operation(scope: SubmissionScope, block: suspend () -> T): T {
        mutex.withLock { if (!active.add(scope)) throw OutboxException("The previous send is still being checked.") }
        try { return block() }
        finally { withContext(NonCancellable) { mutex.withLock { active.remove(scope) } } }
    }
    suspend fun send(scope: SubmissionScope, request: SendMessageRequest, draft: String,
                     transport: SubmissionTransport, composer: ComposerDraft? = null): CommittedSubmission = operation(scope) {
        val saved = pending(scope)
        if (saved != null) {
            val proposed = request.toBuilder().setSubmissionId(saved.id).build()
            val original = ProtoJson.parse(saved.request, SendMessageRequest.newBuilder()) as SendMessageRequest
            if (proposed == original) {
                saved.rejection?.failure()?.let { if (it.code == "AI_CONSENT_REQUIRED") throw it }
                val retry = saved.copy(rejection = null)
                disk { write(retry) }
                return@operation resolveWithRecovery(retry, true, transport)
            }
            if (saved.rejection == null || saved.receipt != null || saved.terminalCode != null) {
                throw OutboxException("Check the original send before sending an edited draft.")
            }
        }
        val id = uuidV7()
        val value = PendingSubmission(scope, id, ProtoJson.print(request.toBuilder().setSubmissionId(id).build()), draft, composer = composer)
        disk { write(value) } // Durable before POST; storage failures cannot fall back to memory.
        resolveWithRecovery(value, false, transport)
    }
    /** Update only the review, never the saved request or a newer submission. */
    suspend fun replaceReview(expected: PendingSubmission, rejection: SavedRejection): PendingSubmission = disk {
        check(expected.scope !in active && read(expected.scope) == expected) {
            "The saved send changed. Check it again."
        }
        expected.copy(rejection = rejection).also { write(it) }
    }

    suspend fun recover(scope: SubmissionScope, transport: SubmissionTransport, reviewed: Boolean = false, expectedID: String? = null): CommittedSubmission? = operation(scope) {
        var saved = pending(scope) ?: return@operation null
        check(expectedID == null || saved.id == expectedID) { "The saved send changed. Review it before retrying." }
        if (!reviewed) saved.rejection?.let { throw it.failure() }
        saved = saved.copy(rejection = null)
        disk { write(saved) }
        resolve(saved, true, transport)
    }
    private fun uncertain(error: Exception): Boolean = error is IOException ||
        (error is SubmissionFailure && (error.status >= 500 || error.status == 401))
    private suspend fun resolveWithRecovery(saved: PendingSubmission, lookupFirst: Boolean, transport: SubmissionTransport): CommittedSubmission {
        try { return resolve(saved, lookupFirst, transport) }
        catch (error: CancellationException) { throw error }
        catch (error: Exception) {
            if (!uncertain(error)) throw error
            // Still inside this scope's active operation: another action cannot
            // replace the original intent between timeout and receipt lookup.
            return resolve(pending(saved.scope) ?: throw error, true, transport)
        }
    }
    private fun receipt(raw: String, saved: PendingSubmission): SubmissionReceipt {
        val receipt = ProtoJson.parseResponse(raw, SubmissionReceipt.newBuilder()) as SubmissionReceipt
        check(receipt.submissionId == saved.id && receipt.submissionStatus == "COMMITTED" &&
            canonicalUuid(receipt.messageId) && receipt.hasAcceptedAt() && receipt.acceptedTargetsList.all {
                canonicalUuid(it.botId) && canonicalUuid(it.sessionId) && canonicalUuid(it.turnId)
            }) { "The server returned an unexpected receipt. Check the original send again." }
        return receipt
    }
    private suspend fun resolve(saved: PendingSubmission, lookupFirst: Boolean, transport: SubmissionTransport): CommittedSubmission {
        saved.terminalCode?.let { throw OutboxException("The original send needs attention ($it).") }
        var attemptedSubmission = false
        try {
            if (saved.receipt != null) {
                val confirmed = if (lookupFirst) receipt(transport.lookup(saved), saved) else receipt(saved.receipt, saved)
                return CommittedSubmission(saved, confirmed)
            }
            val raw = if (lookupFirst) {
                try { transport.lookup(saved) }
                catch (error: SubmissionFailure) {
                    if (error.status != 404 || error.code != "SUBMISSION_UNKNOWN") throw error
                    attemptedSubmission = true; transport.submit(saved)
                }
            } else { attemptedSubmission = true; transport.submit(saved) }
            val confirmed = receipt(raw, saved)
            val committed = saved.copy(receipt = raw)
            disk { write(committed) }
            return CommittedSubmission(committed, confirmed)
        } catch (error: SubmissionFailure) {
            if (error.code in setOf("SUBMISSION_EXPIRED", "SUBMISSION_DELETED", "IDEMPOTENCY_CONFLICT")) {
                disk { write(saved.copy(terminalCode = error.code)) }
            } else if (attemptedSubmission && saved.receipt == null && error.definitive) {
                disk { write(saved.copy(rejection = SavedRejection(error.status, ProtoJson.print(error.envelope)))) }
            }
            throw error
        }
    }
    companion object {
        fun canonicalUuid(value: String): Boolean = runCatching { UUID.fromString(value).toString() == value }.getOrDefault(false)
        fun uuidV7(nowMillis: Long = System.currentTimeMillis()): String {
            val random = UUID.randomUUID()
            val most = ((nowMillis.coerceAtLeast(0) and 0xffffffffffffL) shl 16) or 0x7000L or (random.mostSignificantBits and 0xfffL)
            val least = (random.leastSignificantBits and 0x3fffffffffffffffL) or Long.MIN_VALUE
            return UUID(most, least).toString()
        }
    }
}
