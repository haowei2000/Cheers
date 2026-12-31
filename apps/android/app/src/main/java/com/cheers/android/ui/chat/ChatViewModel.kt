package com.cheers.android.ui.chat

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.cheers.android.data.api.ChannelMemberDto
import com.cheers.android.data.api.ChannelSessionDto
import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.submissions.PendingSubmission
import com.cheers.android.data.submissions.SubmissionFailure
import com.cheers.contracts.chat.v2.AIDataDisclosure
import com.cheers.android.data.api.ConsentGrant
import com.cheers.android.data.api.SendMessageRequest
import com.cheers.android.data.api.userMessage
import com.cheers.android.data.ws.ChatSocket
import com.cheers.android.data.ws.ConnectionStatus
import com.cheers.android.data.ws.SocketEvent
import com.cheers.android.di.AppContainer
import com.cheers.android.di.SessionState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import com.cheers.android.data.ws.ResourceException
import com.cheers.android.data.api.ChannelArtifact
import java.io.OutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.put
import com.cheers.android.data.api.ArtifactContent

data class SessionTarget(val bot: ChannelMemberDto, val session: ChannelSessionDto) {
    val botName get() = bot.displayName ?: bot.username ?: bot.memberId
    val label get() = listOfNotNull(session.role, session.id.take(8)).joinToString(" · ")
}

data class ChatUiState(
    val title: String,
    val isDm: Boolean,
    /** Ascending by channel_seq; in-flight placeholders (null seq) last. */
    val messages: List<MessageDto> = emptyList(),
    val deletedIds: Set<String> = emptySet(),
    val loading: Boolean = true,
    val loadingOlder: Boolean = false,
    val hasMoreBefore: Boolean = false,
    val onlineCount: Int = 0,
    val memberCount: Int = 0,
    val bots: List<ChannelMemberDto> = emptyList(),
    val target: SessionTarget? = null,
    val targets: List<SessionTarget> = emptyList(),
    val loadingTargets: Boolean = false,
    val targetError: Boolean = false,
    val targetUnavailable: Boolean = false,
    val connection: ConnectionStatus = ConnectionStatus.CONNECTING,
    val sending: Boolean = false,
    val pendingSubmission: PendingSubmission? = null,
    val submissionError: String? = null,
    val consentReview: List<AIDataDisclosure> = emptyList(),
    val savingArtifact: Boolean = false,
    val artifactSaveStatus: String? = null,
    /** Transient, surfaced as a snackbar then cleared. */
    val transientError: String? = null,
    /** Fatal (signed out / kicked from channel). */
    val fatalError: String? = null,
    val currentUserId: String? = null,
)

/**
 * Mirrors the web ChannelView state machine (ChannelView.tsx):
 * REST initial page → WS subscribe → since_seq catch-up on every (re)subscribe,
 * message_stream deltas appended to the placeholder, stable seq ordering.
 */
class ChatViewModel(
    private val container: AppContainer,
    private val channelId: String,
    initialTitle: String,
    isDm: Boolean,
) : ViewModel() {

    private val initialSession = container.currentSessionOrNull()
    private val identity = initialSession?.identity
    private val authRepository = container.authRepository
    private val json = container.json

    private val _state = MutableStateFlow(
        ChatUiState(
            title = initialTitle.ifBlank { "Conversation" },
            isDm = isDm,
            currentUserId = initialSession?.userId,
        ),
    )
    val state: StateFlow<ChatUiState> = _state.asStateFlow()

    /** Composer draft (survives rotation with the VM). */
    val draft = MutableStateFlow("")

    private var socket: ChatSocket? = null
    val artifacts = ArtifactController(viewModelScope, json) { resource, params -> request(resource, params) }
    private var loadedOnce = false
    private var markReadJob: Job? = null

    init {
        val session = initialSession
        if (session == null) {
            _state.update { it.copy(loading = false, fatalError = "Not signed in") }
        } else {
            val s = ChatSocket(
                client = container.httpClient,
                json = json,
                wsUrl = container.wsUrl(session.serverUrl),
                identity = session.identity,
                authRepository = authRepository,
                channelId = channelId,
                scope = viewModelScope,
            )
            socket = s
            viewModelScope.launch { s.events.collect(::onSocketEvent) }
            viewModelScope.launch {
                s.status.collect { st ->
                    if (isCurrent()) _state.update { it.copy(connection = st) }
                }
            }
            viewModelScope.launch {
                var observedToken = session.token
                container.sessionState.collect { state ->
                    val current = (state as? SessionState.LoggedIn)?.session
                    if (current == null || current.identity != session.identity) {
                        s.stop()
                    } else if (current.token != observedToken) {
                        observedToken = current.token
                        s.credentialsChanged()
                    }
                }
            }
            s.start()
            viewModelScope.launch { initialLoad() }
            viewModelScope.launch { loadMembers() }
            recoverSubmission()
        }
    }

    override fun onCleared() {
        socket?.stop()
        super.onCleared()
    }

    private suspend fun isCurrent(): Boolean =
        identity?.let { authRepository.isCurrent(it) } == true

    /** Bind each call to this page's login; refresh never retargets an old VM. */
    private suspend fun scopedApi(): CheersApi = container.scopedApi(identity)

    private suspend fun request(resource: String, params: JsonObject): JsonElement =
        socket?.request(resource, params) ?: throw ResourceException("OFFLINE", "Not connected")

    // ── Ordering (clone of web sortMessages/upsertMessage) ──

    private fun seqKey(m: MessageDto): Long = m.channelSeq ?: Long.MAX_VALUE

    private fun sort(msgs: List<MessageDto>): List<MessageDto> =
        msgs.sortedBy { seqKey(it) } // stable: arrival order preserved among equals

    private fun upsert(msgs: List<MessageDto>, incoming: MessageDto): List<MessageDto> {
        val idx = msgs.indexOfFirst { it.msgId == incoming.msgId }
        if (idx == -1) return sort(msgs + incoming)
        val reorder = msgs[idx].channelSeq != incoming.channelSeq
        val merged = incoming.copy(
            createdAt = incoming.createdAt ?: msgs[idx].createdAt,
        )
        val next = msgs.toMutableList().also { it[idx] = merged }
        return if (reorder) sort(next) else next
    }

    private fun merge(msgs: List<MessageDto>, incoming: List<MessageDto>): List<MessageDto> {
        var out = msgs
        for (m in incoming) out = upsert(out, m)
        return out
    }

    private val lastSeq: Long?
        get() = _state.value.messages.mapNotNull { it.channelSeq }.maxOrNull()

    // ── Loading ──

    private suspend fun initialLoad() {
        try {
            val page = scopedApi().listMessages(channelId, limit = 50)
            if (!isCurrent()) return
            _state.update {
                it.copy(
                    messages = merge(it.messages, page.messages),
                    hasMoreBefore = page.meta.hasMoreBefore,
                    loading = false,
                )
            }
            loadedOnce = true
            scheduleMarkRead()
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            if (!isCurrent()) return
            _state.update { it.copy(loading = false, fatalError = t.userMessage(json)) }
        }
    }

    /** Heal the gap after every (re)subscribe ack, exactly like the web client. */
    private suspend fun catchUp() {
        val since = lastSeq
        try {
            // No seq known yet (channel was empty) → re-pull the newest page.
            val page = if (since == null) {
                scopedApi().listMessages(channelId, limit = 50)
            } else {
                scopedApi().listMessages(channelId, sinceSeq = since)
            }
            if (!isCurrent()) return
            if (page.messages.isNotEmpty()) {
                _state.update { st ->
                    st.copy(
                        messages = merge(st.messages, page.messages),
                        hasMoreBefore = if (since == null) {
                            page.meta.hasMoreBefore
                        } else {
                            st.hasMoreBefore
                        },
                    )
                }
                scheduleMarkRead()
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            // transient; next reconnect retries
        }
    }

    fun loadOlder() {
        val s = _state.value
        if (s.loadingOlder || !s.hasMoreBefore || !loadedOnce) return
        val oldest = s.messages.firstOrNull { it.channelSeq != null }?.msgId ?: return
        _state.update { it.copy(loadingOlder = true) }
        viewModelScope.launch {
            try {
                val page = scopedApi().listMessages(channelId, before = oldest, limit = 50)
                if (!isCurrent()) return@launch
                _state.update {
                    it.copy(
                        messages = merge(it.messages, page.messages),
                        hasMoreBefore = page.meta.hasMoreBefore,
                        loadingOlder = false,
                    )
                }
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                if (!isCurrent()) return@launch
                _state.update {
                    it.copy(loadingOlder = false, transientError = t.userMessage(json))
                }
            }
        }
    }

    private suspend fun loadMembers() {
        try {
            val members = scopedApi().listMembers(channelId)
            if (isCurrent()) _state.update { it.copy(memberCount = members.size, bots = members.filter { m -> m.memberType == "bot" }) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            // Presence and subsequent reloads can recover a transient failure.
        }
    }

    // ── Realtime ──

    private suspend fun onSocketEvent(event: SocketEvent) {
        if (!isCurrent()) return
        when (event) {
            SocketEvent.Subscribed -> {
                if (loadedOnce) viewModelScope.launch { catchUp() }
                artifacts.refresh()
                recoverSubmission()
            }
            SocketEvent.ArtifactsChanged -> artifacts.refresh()
            is SocketEvent.NewMessage -> {
                _state.update { it.copy(messages = upsert(it.messages, event.message)) }
                scheduleMarkRead()
            }
            is SocketEvent.StreamDelta -> {
                _state.update { st ->
                    val idx = st.messages.indexOfFirst { it.msgId == event.msgId }
                    if (idx == -1) {
                        // Defensive (mirrors web handleStreamDelta): a delta beat its
                        // placeholder bubble — synthesize one so deltas accumulate;
                        // message_done still finalizes it.
                        val placeholder = MessageDto(
                            msgId = event.msgId,
                            channelId = channelId,
                            senderType = "bot",
                            content = event.delta,
                            isPartial = true,
                        )
                        st.copy(messages = upsert(st.messages, placeholder))
                    } else {
                        val msgs = st.messages.toMutableList()
                        msgs[idx] = msgs[idx].copy(content = msgs[idx].content + event.delta)
                        st.copy(messages = msgs)
                    }
                }
            }
            is SocketEvent.StreamDone -> {
                _state.update {
                    it.copy(messages = upsert(it.messages, event.message.copy(isPartial = false)))
                }
                scheduleMarkRead()
            }
            is SocketEvent.MessageDeleted -> {
                _state.update { it.copy(deletedIds = it.deletedIds + event.msgId) }
            }
            is SocketEvent.Presence -> {
                _state.update { it.copy(onlineCount = event.data.count) }
            }
            is SocketEvent.AuthError -> {
                _state.update { it.copy(transientError = "Realtime connection: ${event.reason}") }
            }
            is SocketEvent.ChannelError -> {
                _state.update { it.copy(fatalError = event.reason) }
            }
        }
    }

    // ── Actions ──

    fun loadTargets() {
        if (_state.value.loadingTargets) return
        _state.update { it.copy(loadingTargets = true, targetError = false, targets = emptyList()) }
        viewModelScope.launch {
            try {
                val api = scopedApi()
                val bots = api.listMembers(channelId).filter { it.memberType == "bot" }
                val choices = bots.flatMap { bot ->
                    api.listSessions(channelId, bot.memberId).sessions
                        .filterNot { it.status in setOf("closed", "detached", "expired") }
                        .map { SessionTarget(bot, it) }
                }
                if (isCurrent()) _state.update { state ->
                    val selected = state.target
                    val current = choices.find { it.session.id == selected?.session?.id }
                    state.copy(bots = bots, targets = choices, target = current ?: selected,
                        targetUnavailable = selected != null && current == null)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                if (isCurrent()) _state.update { it.copy(targetError = true) }
            } finally {
                _state.update { it.copy(loadingTargets = false) }
            }
        }
    }

    fun selectTarget(target: SessionTarget?) {
        _state.update { it.copy(target = target, targetUnavailable = false) }
    }

    fun send() {
        val original = draft.value
        val text = original.trim()
        val account = identity ?: return
        val state = _state.value
        if (text.isEmpty() || state.sending || state.targetUnavailable) return
        val request = SendMessageRequest(content = text, sessionId = state.target?.session?.id)
        _state.update { it.copy(sending = true, submissionError = null) }
        viewModelScope.launch {
            try {
                val sent = container.messageSubmissions.send(account, channelId, request, original)
                if (!isCurrent()) return@launch
                if (draft.value == original) draft.value = ""
                _state.update { it.copy(messages = upsert(it.messages, sent), pendingSubmission = null, consentReview = emptyList()) }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { submissionFailed(e)
            } finally { _state.update { it.copy(sending = false) } }
        }
    }

    /** Reopen/reconnect checks the original saved intent before any same-ID retry. */
    fun recoverSubmission(reviewed: Boolean = false, expectedID: String? = null) {
        val account = identity ?: return
        if (_state.value.sending) return
        _state.update { it.copy(sending = true, submissionError = null) }
        viewModelScope.launch {
            try {
                val pending = container.messageSubmissions.pending(account, channelId)
                if (!isCurrent()) return@launch
                _state.update { it.copy(pendingSubmission = pending) }
                if (pending != null && draft.value.isEmpty()) draft.value = pending.draft
                val recovered = container.messageSubmissions.recover(account, channelId, reviewed, expectedID ?: pending?.id)
                if (recovered != null && isCurrent()) {
                    if (draft.value == recovered.pending.draft) draft.value = ""
                    _state.update { it.copy(messages = upsert(it.messages, recovered.message), pendingSubmission = null, consentReview = emptyList()) }
                }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { submissionFailed(e)
            } finally { _state.update { it.copy(sending = false) } }
        }
    }

    private suspend fun submissionFailed(error: Exception) {
        if (!isCurrent()) return
        val pending = try { container.messageSubmissions.pending(identity!!, channelId) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { _state.value.pendingSubmission }
        if (!isCurrent()) return
        val notices = (error as? SubmissionFailure)?.takeIf { it.code == "AI_CONSENT_REQUIRED" }
            ?.envelope?.error?.aiDisclosuresList.orEmpty()
        _state.update { it.copy(pendingSubmission = pending, submissionError = error.message ?: "Check the original send again.", consentReview = notices) }
    }

    fun retrySubmission() {
        val rejection = _state.value.pendingSubmission?.rejection
        val consent = rejection?.failure()?.code == "AI_CONSENT_REQUIRED"
        recoverSubmission(reviewed = !consent, expectedID = _state.value.pendingSubmission?.id)
    }

    fun cancelConsentReview() { _state.update { it.copy(consentReview = emptyList()) } }

    fun approveConsent() {
        val notices = _state.value.consentReview
        val saved = _state.value.pendingSubmission ?: return
        val reviewedID = saved.id
        val account = identity ?: return
        if (notices.isEmpty() || _state.value.sending) return
        _state.update { it.copy(sending = true) }
        viewModelScope.launch {
            var approved = false
            try {
                for (notice in notices) {
                    check(notice.botId.isNotBlank() && notice.policyVersion.isNotBlank()) { "The consent notice is incomplete." }
                    if (!isCurrent()) return@launch
                    try {
                        val result = scopedApi().grantAiConsent(channelId, notice.botId, ConsentGrant(notice.policyVersion))
                        check(result.consented && result.policyVersion == notice.policyVersion) {
                            "Sharing approval was not confirmed. Review the policy again."
                        }
                    } catch (e: retrofit2.HttpException) {
                        if (e.code() != 409) throw e
                        val refreshed = container.messageSubmissions.refreshReview(account, saved)
                        if (isCurrent()) submissionFailed(requireNotNull(refreshed.rejection).failure())
                        return@launch
                    }
                }
                if (isCurrent()) {
                    _state.update { it.copy(consentReview = emptyList()) }
                    approved = true
                }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { submissionFailed(e)
            } finally { _state.update { it.copy(sending = false) } }
            if (approved) recoverSubmission(reviewed = true, expectedID = reviewedID)
        }
    }

    fun dismissDeletedSubmission() {
        val account = identity ?: return
        if (_state.value.sending) return
        _state.update { it.copy(sending = true) }
        viewModelScope.launch {
            try {
                container.messageSubmissions.dismissTerminal(account, channelId)
                if (isCurrent()) _state.update { it.copy(pendingSubmission = null, submissionError = null) }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) { submissionFailed(e)
            } finally { _state.update { it.copy(sending = false) } }
        }
    }

    fun clearTransientError() {
        _state.update { it.copy(transientError = null) }
    }

    /** SAF owns the chosen destination; no storage permission or bearer URL is exposed. */
    fun saveArtifact(artifact: ChannelArtifact, openOutput: () -> OutputStream?) {
        if (_state.value.savingArtifact) return
        _state.update { it.copy(savingArtifact = true, artifactSaveStatus = null) }
        viewModelScope.launch {
            try {
                if (artifact.sourceKind == "attachment") {
                    scopedApi().downloadFile(artifact.sourceId).use { response ->
                        withContext(Dispatchers.IO) {
                            (openOutput() ?: error("Could not open the selected destination")).use { output ->
                                response.byteStream().use { it.copyTo(output) }
                            }
                        }
                    }
                } else {
                    val raw = request("channel.artifacts.read", buildJsonObject { put("artifact_id", artifact.artifactId) })
                    val value = json.decodeFromJsonElement<ArtifactContent>(raw)
                    val text = value.content
                    check(text != null && !value.truncated) { "The full source is unavailable" }
                    withContext(Dispatchers.IO) {
                        (openOutput() ?: error("Could not open the selected destination")).use { it.write(text.toByteArray(Charsets.UTF_8)) }
                    }
                }
                _state.update { it.copy(artifactSaveStatus = "Saved ${artifact.title}") }
            } catch (error: CancellationException) { throw error
            } catch (error: Exception) {
                _state.update { it.copy(artifactSaveStatus = error.userMessage(json)) }
            } finally {
                _state.update { it.copy(savingArtifact = false) }
            }
        }
    }

    private fun scheduleMarkRead() {
        markReadJob?.cancel()
        markReadJob = viewModelScope.launch {
            delay(500)
            try {
                scopedApi().markRead(channelId)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                // Read receipts are best effort; never replay the POST automatically.
            }
        }
    }

    companion object {
        fun factory(
            container: AppContainer,
            channelId: String,
            title: String,
            isDm: Boolean,
        ): ViewModelProvider.Factory = viewModelFactory {
            initializer { ChatViewModel(container, channelId, title, isDm) }
        }
    }
}
