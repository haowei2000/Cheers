package com.cheers.android.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.cheers.android.data.api.*
import com.cheers.android.di.AppContainer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.*
import kotlinx.coroutines.launch
import kotlinx.serialization.json.*

enum class Destination(val title: String) {
    Chats("Chats"), Activity("Activity"), Fleet("Fleet"), Friends("Friends"), Settings("Settings")
}

data class MobileState(
    val invites: List<Invitation> = emptyList(),
    val approvals: List<MessageDto> = emptyList(),
    val decisions: Map<String, ApprovalResult> = emptyMap(),
    val bots: List<Bot> = emptyList(),
    val hosts: List<FleetHost> = emptyList(),
    val friends: List<Friend> = emptyList(),
    val incoming: List<UserSummary> = emptyList(),
    val outgoing: List<UserSummary> = emptyList(),
    val blocked: List<UserSummary> = emptyList(),
    val results: List<UserSummary> = emptyList(),
    val devices: List<DeviceSession> = emptyList(),
    val loading: Boolean = false,
    val busy: Boolean = false,
    val error: String? = null,
    val open: ChannelDto? = null,
)

fun MessageDto.requestId(): String? {
    if (msgType != "permission" || isDeleted || isPartial) return null
    val data = contentData ?: return null
    if ((data["resolved"] as? JsonPrimitive)?.booleanOrNull != false) return null
    return (data["request_id"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
}

/** Shared by the signed-in navigation graph. All writes are explicit and single-shot. */
class MobileViewModel(private val container: AppContainer) : ViewModel() {
    private val identity = container.currentSessionOrNull()?.identity
    private val mutable = MutableStateFlow(MobileState())
    val state = mutable.asStateFlow()
    private var loading: Job? = null
    private suspend fun current() = identity != null && container.authRepository.isCurrent(identity)

    fun refresh(page: Destination) {
        loading?.cancel()
        loading = viewModelScope.launch {
            mutable.update { it.copy(loading = true, error = null, results = emptyList()) }
            try {
                val api = container.scopedApi(identity)
                val before = mutable.value
                val next = when (page) {
                    Destination.Activity -> {
                        val invitations = api.invitations()
                        val ids = (api.listWorkspaces() + api.personalWorkspace()).distinctBy { it.workspaceId }
                            .flatMap { api.listChannels(it.workspaceId) }.plus(api.listDms()).map { it.channelId }.distinct()
                        val pending = ids.chunked(500).flatMap { api.latestMessages(com.cheers.android.data.api.LatestMessagesRequest(it)).messages }
                            .filter { it.requestId() != null }
                        before.copy(invites = invitations, approvals = pending)
                    }
                    Destination.Fleet -> before.copy(bots = api.bots(), hosts = api.hosts().hosts)
                    Destination.Friends -> before.copy(friends = api.friends(), incoming = api.requests("incoming"),
                        outgoing = api.requests("outgoing"), blocked = api.blocked())
                    Destination.Settings -> before.copy(devices = api.devices())
                    Destination.Chats -> before.copy(invites = api.invitations())
                }
                if (current()) mutable.update { next.copy(decisions = it.decisions, busy = it.busy, open = it.open) }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { showError(e) }
            finally { mutable.update { it.copy(loading = false) } }
        }
    }

    private suspend fun showError(e: Exception) {
        if (current()) mutable.update { it.copy(error = e.userMessage(container.json)) }
    }

    fun clearError() { mutable.update { it.copy(error = null) } }
    fun opened() { mutable.update { it.copy(open = null) } }

    fun perform(refresh: Destination? = null, block: suspend CheersApi.() -> Unit) {
        if (mutable.value.busy) return
        loading?.cancel()
        mutable.update { it.copy(busy = true, error = null) }
        viewModelScope.launch {
            try {
                container.scopedApi(identity).block()
                if (current() && refresh != null) refresh(refresh)
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { showError(e) }
            finally { mutable.update { it.copy(busy = false) } }
        }
    }

    fun message(id: String, bot: Boolean) = perform {
        val key = if (bot) "target_bot_id" else "target_user_id"
        val channel = directMessage(mapOf(key to id))
        if (current()) mutable.update { it.copy(open = channel) }
    }

    fun find(query: String) = perform {
        val users = searchUsers(query.trim())
        if (current()) mutable.update { it.copy(results = users) }
    }

    fun respond(invite: Invitation, accept: Boolean) = perform(Destination.Activity) {
        val action = if (accept) "accept" else "decline"
        when (invite.kind) {
            "workspace_invite" -> workspaceInvite(requireNotNull(invite.workspace), action)
            "channel_invite" -> channelInvite(requireNotNull(invite.channel), action)
            "bot_channel_invite" -> botInvite(requireNotNull(invite.channel), requireNotNull(invite.bot), action)
            "friend_request" -> if (accept) acceptFriend(requireNotNull(invite.requester))
                else cancelRequest(requireNotNull(invite.friendship))
            else -> error("Unsupported invitation")
        }
    }

    fun decide(message: MessageDto, option: String) = perform {
        val request = requireNotNull(message.requestId())
        val latest = getMessage(message.channelId, message.msgId)
        check(latest.channelId == message.channelId && latest.msgId == message.msgId &&
            latest.requestId() == request && latest.contentData == message.contentData &&
            option in latest.approvalOptions().keys && message.msgId !in mutable.value.decisions) {
            "This request changed. Refresh and review it again."
        }
        val result = resolve(message.channelId, request, mapOf("option_id" to option))
        check(result.ok) { "Decision was not accepted." }
        if (current()) mutable.update { it.copy(decisions = it.decisions + (message.msgId to result)) }
    }

    companion object {
        fun factory(container: AppContainer) = viewModelFactory { initializer { MobileViewModel(container) } }
    }
}

fun MessageDto.approvalOptions(): Map<String, String> {
    val items = contentData?.get("options") as? JsonArray ?: return emptyMap()
    val result = mutableMapOf<String, String>()
    for (item in items) {
        val data = item as? JsonObject ?: return emptyMap()
        fun value(key: String) = (data[key] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
        val id = value("option_id") ?: value("optionId") ?: return emptyMap()
        if (id in result) return emptyMap()
        result[id] = value("name") ?: value("kind") ?: id
    }
    return result
}
