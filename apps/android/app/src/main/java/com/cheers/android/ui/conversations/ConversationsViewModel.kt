package com.cheers.android.ui.conversations

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.cheers.android.data.api.ChannelDto
import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.api.WorkspaceDto
import com.cheers.android.data.api.userMessage
import com.cheers.android.di.AppContainer
import com.cheers.android.util.Format
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** One row in the Telegram-style home list. */
data class ConversationRow(
    val channelId: String,
    val title: String,
    val isDm: Boolean,
    val unread: Int,
    val muted: Boolean?,
    /** null until the last-message probe returns. */
    val preview: String?,
    val previewIsBot: Boolean,
    val timeLabel: String,
    /** Seed for the deterministic avatar color (channel id). */
    val avatarSeed: String,
    val lastActivity: java.time.Instant?,
)

data class WorkspaceChip(
    val workspaceId: String,
    val name: String,
    val isPersonal: Boolean,
)

sealed interface ConversationsUiState {
    data object Loading : ConversationsUiState
    data class Error(val message: String) : ConversationsUiState
    data class Ready(
        val workspaces: List<WorkspaceChip>,
        val selectedWorkspaceId: String?,
        val rows: List<ConversationRow>,
        val refreshError: String?,
    ) : ConversationsUiState
}

private data class Preview(
    val text: String,
    val isBot: Boolean,
    val createdAt: String?,
)

class ConversationsViewModel(private val container: AppContainer) : ViewModel() {

    private val initialSession = container.currentSessionOrNull()
    private val identity = initialSession?.identity

    private suspend fun isCurrent(): Boolean =
        identity?.let { container.authRepository.isCurrent(it) } == true

    private suspend fun scopedApi(): CheersApi = container.scopedApi(identity)

    private var workspaces: List<WorkspaceDto> = emptyList()
    private var personalId: String? = null
    private var selectedWorkspaceId: String? = null
    private var channels: List<ChannelDto> = emptyList()
    private var dms: List<ChannelDto> = emptyList()
    private var refreshJob: kotlinx.coroutines.Job? = null
    private var refreshError: String? = null
    private val previews = mutableMapOf<String, Preview>()
    private var muted: Set<String>? = null
    private var loadedOnce = false

    private val _state = MutableStateFlow<ConversationsUiState>(ConversationsUiState.Loading)
    val state: StateFlow<ConversationsUiState> = _state.asStateFlow()

    // No init{} load: the screen's LifecycleResumeEffect triggers refresh() on
    // first composition AND on every return from a chat.

    fun refresh() {
        refreshJob?.cancel()
        if (!loadedOnce) _state.value = ConversationsUiState.Loading
        refreshJob = viewModelScope.launch { load() }
    }

    fun selectWorkspace(workspaceId: String?) {
        selectedWorkspaceId = workspaceId
        publish()
    }

    suspend fun recipients(): List<Recipient> = coroutineScope {
        val api = scopedApi()
        val people = async { api.friends().map { Recipient(it.id, it.displayName ?: it.username, false) } }
        val bots = async { api.bots().filter { it.disabled != true }.map {
            Recipient(it.id, it.displayName ?: it.username ?: it.id, true)
        } }
        val all = people.await() + bots.await()
        check(isCurrent())
        all
    }

    suspend fun createWorkspace(name: String) {
        val workspace = scopedApi().createWorkspace(mapOf("name" to name.trim()))
        check(isCurrent())
        refreshJob?.cancel()
        workspaces = (workspaces + workspace).distinctBy { it.workspaceId }
        selectWorkspace(workspace.workspaceId)
        refresh()
    }

    suspend fun createConversation(name: String, privateChannel: Boolean, voice: Boolean,
                                   recipient: Recipient?): ConversationRow {
        val api = scopedApi()
        val channel = if (recipient != null) {
            val field = if (recipient.bot) "target_bot_id" else "target_user_id"
            api.directMessage(mapOf(field to recipient.id))
        } else {
            val workspace = selectedWorkspaceId ?: personalId ?: workspaces.first().workspaceId
            api.createChannel(com.cheers.android.data.api.NewChannel(workspace, name.trim(),
                if (privateChannel) "private" else "public", "text", if (voice) listOf("voice") else emptyList()))
                .copy(workspaceId = workspace)
        }
        check(isCurrent())
        refreshJob?.cancel()
        if (recipient == null) channels = (listOf(channel) + channels).distinctBy { it.channelId }
        else dms = (listOf(channel) + dms).distinctBy { it.channelId }
        publish()
        return channel.toRow(recipient != null)
    }

    fun act(row: ConversationRow, action: RowAction) {
        refreshJob?.cancel()
        refreshJob = viewModelScope.launch {
            val id = row.channelId
            try {
                val api = scopedApi()
                when (action) {
                    RowAction.Read -> api.markRead(id)
                    RowAction.Mute -> api.setMuted(id, mapOf("muted" to !requireNotNull(row.muted)))
                    RowAction.Leave -> api.leave(id)
                }
                if (!isCurrent()) return@launch
                when (action) {
                    RowAction.Read -> {
                        channels = channels.map { if (it.channelId == id) it.copy(unreadCount = 0) else it }
                        dms = dms.map { if (it.channelId == id) it.copy(unreadCount = 0) else it }
                    }
                    RowAction.Mute -> muted = if (row.muted == true) muted.orEmpty() - id else muted.orEmpty() + id
                    RowAction.Leave -> {
                        channels = channels.filterNot { it.channelId == id }
                        previews.remove(id)
                    }
                }
                refreshError = null
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) {
                if (!isCurrent()) return@launch
                refreshError = e.userMessage(container.json)
            }
            publish()
        }
    }

    fun errorText(error: Throwable) = error.userMessage(container.json)

    private suspend fun load() {
        try {
            val api = scopedApi()
            val (personal, teams, incomingDms) = coroutineScope {
                val home = async { api.personalWorkspace() }
                val teams = async { api.listWorkspaces() }
                val direct = async { api.listDms() }
                Triple(home.await(), teams.await(), direct.await())
            }
            val scopes = (listOf(personal) + teams).distinctBy { it.workspaceId }
            val incoming = coroutineScope {
                scopes.map { ws -> async {
                    api.listChannels(ws.workspaceId).map { it.copy(workspaceId = ws.workspaceId) }
                } }.flatMap { it.await() }
            }
            if (!isCurrent()) return
            workspaces = scopes
            personalId = personal.workspaceId
            if (scopes.none { it.workspaceId == selectedWorkspaceId }) selectedWorkspaceId = null
            dms = incomingDms
            val directIds = dms.map { it.channelId }.toSet()
            channels = incoming.filterNot { it.channelId in directIds }.distinctBy { it.channelId }
            loadedOnce = true
            refreshError = null
            publish()
            val preferences = api.mutedChannels()
            if (!isCurrent()) return
            muted = preferences.ids
            publish()
            val latest = (channels + dms).map { it.channelId }.chunked(500).flatMap {
                api.latestMessages(com.cheers.android.data.api.LatestMessagesRequest(it)).messages
            }
            if (!isCurrent()) return
            previews.clear()
            latest.forEach { previews[it.channelId] = it.toPreview() }
            publish()
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            if (!isCurrent()) return
            val error = t.userMessage(container.json)
            if (loadedOnce) {
                refreshError = error
                publish()
            } else _state.value = ConversationsUiState.Error(error)
        }
    }

    private fun MessageDto.toPreview(): Preview {
        val ownId = initialSession?.userId
        val body = when {
            msgType == "permission" -> "Approval request"
            content.isBlank() && files.isNotEmpty() -> "Attachment"
            content.isBlank() && isPartial -> "…"
            else -> content.replace('\n', ' ').trim()
        }
        val prefix = when {
            senderType == "user" && senderId != null && senderId == ownId -> "You: "
            senderType == "bot" -> "" // BOT pill is rendered by the row instead
            !senderName.isNullOrBlank() -> "$senderName: "
            else -> ""
        }
        return Preview(
            text = prefix + body,
            isBot = senderType == "bot",
            createdAt = createdAt,
        )
    }

    private fun publish() {
        val chips = workspaces.map {
            WorkspaceChip(
                workspaceId = it.workspaceId,
                name = if (it.workspaceId == personalId) "Personal" else it.name,
                isPersonal = it.workspaceId == personalId,
            )
        }
        _state.value = ConversationsUiState.Ready(
            workspaces = chips,
            selectedWorkspaceId = selectedWorkspaceId,
            rows = (channels.filter { selectedWorkspaceId == null || it.workspaceId == selectedWorkspaceId }
                .map { it.toRow(isDm = false) } +
                if (selectedWorkspaceId == null || selectedWorkspaceId == personalId) dms.map { it.toRow(true) }
                else emptyList()).sortedByDescending { it.lastActivity },
            refreshError = refreshError,
        )
    }

    private fun ChannelDto.toRow(isDm: Boolean): ConversationRow {
        val preview = previews[channelId]
        return ConversationRow(
            channelId = channelId,
            title = if (isDm) (peerName ?: name.ifBlank { "Direct Message" }) else name,
            isDm = isDm,
            unread = unreadCount,
            muted = muted?.contains(channelId),
            preview = preview?.text ?: purpose?.takeIf { it.isNotBlank() },
            previewIsBot = preview?.isBot ?: false,
            timeLabel = Format.conversationStamp(preview?.createdAt),
            avatarSeed = channelId,
            lastActivity = Format.parseInstant(preview?.createdAt),
        )
    }

    companion object {
        fun factory(container: AppContainer): ViewModelProvider.Factory = viewModelFactory {
            initializer { ConversationsViewModel(container) }
        }
    }
}
