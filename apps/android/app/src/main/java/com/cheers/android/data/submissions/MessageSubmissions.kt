package com.cheers.android.data.submissions

import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.api.SendMessageRequest
import com.cheers.android.data.auth.SessionIdentity
import com.cheers.contracts.ProtoJson
import com.cheers.contracts.chat.v2.AIDataDisclosure
import com.cheers.contracts.chat.v2.ApiError
import com.cheers.contracts.chat.v2.ContextReference
import com.cheers.contracts.chat.v2.ErrorEnvelope
import com.cheers.contracts.chat.v2.ForwardContent
import com.cheers.contracts.chat.v2.ReadReference
import com.cheers.contracts.chat.v2.TextContent
import java.io.IOException
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.ResponseBody
import retrofit2.Response

data class RecoveredMessage(val pending: PendingSubmission, val message: MessageDto)

/** Shared transport structure, explicit Android lifecycle/auth adapters. */
class MessageSubmissions(
    private val outbox: SubmissionOutbox,
    private val api: suspend (SessionIdentity) -> CheersApi,
) {
    fun scope(identity: SessionIdentity, channel: String): SubmissionScope {
        val url = identity.serverUrl.toHttpUrl()
        require(url.username.isEmpty() && url.password.isEmpty() && url.query == null && url.fragment == null &&
            url.encodedPath.endsWith("/api/v1/")) { "Invalid signed-in server URL." }
        return SubmissionScope(url.toString(), identity.userId, channel)
    }
    suspend fun pending(identity: SessionIdentity, channel: String) = outbox.pending(scope(identity, channel))
    suspend fun send(identity: SessionIdentity, channel: String, request: SendMessageRequest, draft: String, composer: ComposerDraft? = null): RecoveredMessage {
        val scope = scope(identity, channel)
        val committed = outbox.send(scope, request.toProto(), draft, transport(identity), composer)
        return RecoveredMessage(committed.pending, materialize(identity, committed))
    }
    suspend fun recover(identity: SessionIdentity, channel: String, reviewed: Boolean = false, expectedID: String? = null): RecoveredMessage? {
        val committed = outbox.recover(scope(identity, channel), transport(identity), reviewed, expectedID) ?: return null
        return RecoveredMessage(committed.pending, materialize(identity, committed))
    }
    suspend fun refreshReview(identity: SessionIdentity, saved: PendingSubmission): PendingSubmission {
        check(saved.scope == scope(identity, saved.scope.channel))
        val refusal = requireNotNull(saved.rejection).failure()
        check(refusal.code == "AI_CONSENT_REQUIRED")
        val current = api(identity).aiDisclosures(saved.scope.channel).map {
            ProtoJson.parseResponse(it.toString(), AIDataDisclosure.newBuilder()) as AIDataDisclosure
        }
        // Never add unrelated processors from the channel-wide disclosure list.
        val updates = refusal.envelope.error.aiDisclosuresList.map { old ->
            current.singleOrNull { it.botId == old.botId && it.policyVersion.isNotBlank() }
                ?: error("Sharing information is unavailable. Check this send again.")
        }
        val envelope = refusal.envelope.toBuilder()
        envelope.errorBuilder.clearAiDisclosures().addAllAiDisclosures(updates)
        return outbox.replaceReview(saved, SavedRejection(refusal.status, ProtoJson.print(envelope.build())))
    }

    suspend fun dismissTerminal(identity: SessionIdentity, channel: String) = outbox.dismissTerminal(scope(identity, channel))
    private suspend fun materialize(identity: SessionIdentity, committed: CommittedSubmission): MessageDto {
        val scope = committed.pending.scope
        val message = api(identity).getMessage(scope.channel, committed.receipt.messageId)
        check(message.msgId == committed.receipt.messageId && message.channelId == scope.channel) { "Unexpected message projection. Check the original send again." }
        outbox.acknowledge(scope, committed.pending.id)
        return message
    }
    private fun transport(identity: SessionIdentity) = object : SubmissionTransport {
        override suspend fun submit(pending: PendingSubmission): String {
            check(scope(identity, pending.scope.channel) == pending.scope)
            val response = api(identity).submitMessage(v2URL(identity, pending.scope.channel, "messages"), pending.request.toRequestBody("application/json".toMediaType()))
            return read(response)
        }
        override suspend fun lookup(pending: PendingSubmission): String {
            check(scope(identity, pending.scope.channel) == pending.scope)
            return read(api(identity).submissionReceipt(v2URL(identity, pending.scope.channel, "submissions", pending.id)))
        }
    }
    private fun v2URL(identity: SessionIdentity, channel: String, vararg path: String): okhttp3.HttpUrl {
        val base = scope(identity, channel).server.toHttpUrl()
        return base.newBuilder().encodedPath(base.encodedPath.removeSuffix("v1/") + "v2/")
            .addPathSegment("channels").addPathSegment(channel).apply { path.forEach { addPathSegment(it) } }.build()
    }
    private fun read(response: Response<ResponseBody>): String {
        if (response.isSuccessful) return response.body()?.use { it.string() } ?: throw IOException("No submission response.")
        val raw = response.errorBody()?.use { it.string() }.orEmpty()
        val error = runCatching { ProtoJson.parseResponse(raw, ErrorEnvelope.newBuilder()) as ErrorEnvelope }.getOrNull()
            ?.takeIf { it.hasError() && it.error.code.isNotBlank() }
            ?: ErrorEnvelope.newBuilder().setError(ApiError.newBuilder().setCode("UNEXPECTED_RESPONSE")
                .setMessage("The server could not confirm this send. Check the original send again.")).build()
        throw SubmissionFailure(response.code(), error)
    }
}

fun SendMessageRequest.toProto(): com.cheers.contracts.chat.v2.SendMessageRequest {
    val value = com.cheers.contracts.chat.v2.SendMessageRequest.newBuilder()
    if (forward != null) {
        value.setForward(ForwardContent.newBuilder().setSourceChannelId(forward.sourceChannelId).addAllMessageIds(forward.messageIds))
    } else {
        require(msgType == null || msgType == "text") { "Unsupported message content." }
        value.setText(TextContent.newBuilder().setContent(content))
    }
    replyToMsgId?.let(value::setReplyToMsgId)
    sessionId?.let(value::setSessionId)
    value.addAllFileIds(fileIds.orEmpty()).addAllMentionIds(mentionIds.orEmpty()).addAllMentionNames(mentionNames)
    contextPrompt?.let(value::setContextPrompt)
    for (reference in contextRefs) {
        val item = ContextReference.newBuilder().setRead(ReadReference.newBuilder()
            .setVerb(reference.verb).setParamsJson(reference.params.toString()))
        reference.label?.let(item::setLabel)
        value.addContextRefs(item)
    }
    return value.build()
}
