package com.cheers.android.ui.chat

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import com.cheers.android.data.api.AgentSession
import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.ContextReference
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.submissions.DraftFile
import com.cheers.android.data.submissions.Target
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody
import okio.BufferedSink
import okio.source

data class SessionChoice(val target: Target, val primary: Boolean, val status: String?, val permissionMode: String?)

fun AgentSession.isAvailable() = status !in setOf("closed", "detached", "expired")

fun AgentSession.choice(botId: String, name: String): SessionChoice {
    val tag = if (primary == true) "Primary" else "Session · ${id.takeLast(8)}"
    return SessionChoice(Target(botId, id, "$name · $tag"), primary == true, status, config?.permissionMode)
}

suspend fun CheersApi.sessionChoices(channel: String): List<SessionChoice> =
    listMembers(channel).filter { it.memberType == "bot" }.flatMap { bot ->
        sessions(channel, bot.memberId).sessions.filter { it.isAvailable() }.map { session ->
            val name = bot.displayName ?: bot.username ?: bot.memberId
            session.choice(bot.memberId, name)
        }
    }

fun contextOptions(channel: String, message: MessageDto? = null): List<ContextReference> {
    val params = buildJsonObject { put("channel_id", channel) }
    if (message == null) return listOf(
        ContextReference("channel.plan.read", params, "Plan"),
        ContextReference("channel.activity.read", params, "Recent decisions"),
        ContextReference("channel.sessions.read", params, "Sessions"),
        ContextReference("channel.usage.read", params, "Cost"),
    )
    val seq = message.channelSeq ?: return emptyList()
    return listOf(ContextReference("channel.messages.by-seq", buildJsonObject {
        put("channel_id", channel)
        put("min_seq", seq)
        put("max_seq", seq)
    }, "Message #$seq"))
}

suspend fun CheersApi.attach(channel: String, resolver: ContentResolver, uri: Uri): DraftFile =
    withContext(Dispatchers.IO) {
        require(uri.scheme == ContentResolver.SCHEME_CONTENT) { "Choose a document from Files." }
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: "attachment"
        val type = resolver.getType(uri) ?: "application/octet-stream"
        val body = object : RequestBody() {
            override fun contentType() = type.toMediaType()
            override fun writeTo(sink: BufferedSink) {
                val stream = resolver.openInputStream(uri) ?: error("Cannot open this file.")
                stream.source().use { sink.writeAll(it) }
            }
        }
        val file = uploadFile(channel, name, type, body)
        DraftFile(file.fileId, file.originalFilename.ifBlank { name })
    }
