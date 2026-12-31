package com.cheers.android.data.submissions

import com.cheers.android.data.api.ContextReference
import com.cheers.android.data.api.SendMessageRequest
import java.util.UUID
import kotlinx.serialization.Serializable

// Only stable IDs and display names belong here. Never persist URLs, grants or file bytes.
@Serializable
data class Target(val botId: String, val sessionId: String, val label: String)

@Serializable
data class DraftFile(val id: String, val name: String)

@Serializable
data class DraftReference(val reference: ContextReference, val owner: String = UUID.randomUUID().toString())

@Serializable
data class DraftReply(val id: String, val label: String, val owner: String = UUID.randomUUID().toString())

@Serializable
data class DraftMention(val id: String, val label: String, val group: Boolean = false)

@Serializable
data class ComposerDraft(
    val text: String = "",
    val textOwner: String = UUID.randomUUID().toString(),
    val target: Target? = null,
    val reply: DraftReply? = null,
    val references: List<DraftReference> = emptyList(),
    val mentions: List<DraftMention> = emptyList(),
    val files: List<DraftFile> = emptyList(),
) {
    fun edit(value: String) = copy(text = value, textOwner = UUID.randomUUID().toString(),
        mentions = mentions.filter { value.contains("@${it.label}") })

    fun mention(item: DraftMention) = edit(text.trimEnd().let {
        if (it.isEmpty()) "@${item.label} " else "$it @${item.label} "
    }).copy(mentions = (mentions + item).distinct())

    fun request() = SendMessageRequest(
        mentionIds = mentions.filterNot { it.group }.map { it.id },
        mentionNames = mentions.filter { it.group }.map { it.id },
        content = text.trim(), replyToMsgId = reply?.id, sessionId = target?.sessionId,
        contextRefs = references.map { it.reference }, fileIds = files.map { it.id },
    )

    // Re-entering identical text or reselecting a reference transfers ownership.
    fun confirmed(sent: ComposerDraft) = copy(
        text = if (textOwner == sent.textOwner) "" else text,
        mentions = if (textOwner == sent.textOwner) emptyList() else mentions,
        reply = reply?.takeUnless { it.owner == sent.reply?.owner },
        references = references - sent.references.toSet(),
        files = files - sent.files.toSet(),
    )
}
