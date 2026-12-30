package com.cheers.android.ui.chat

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.cheers.android.data.api.CheersApi
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.submissions.PendingSubmission
import com.cheers.android.data.submissions.SubmissionFailure
import com.cheers.contracts.chat.v2.AIDataDisclosure
import com.cheers.android.data.api.ConsentGrant
import com.cheers.android.data.submissions.ComposerDraft
import com.cheers.android.data.submissions.DraftReference
import com.cheers.android.data.api.ContextReference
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
    val members: List<com.cheers.android.data.api.ChannelMemberDto> = emptyList(),
    val membersError: String? = null,
    val memberCount: Int = 0,
    val connection: ConnectionStatus = ConnectionStatus.CONNECTING,
    val draft: ComposerDraft? = null,
    val sending: Boolean = false,
    val uploading: Boolean = false,
    val choices: List<SessionChoice> = emptyList(),
    val loadingChoices: Boolean = false,
    val choicesError: String? = null,
    val controls: Map<String, com.cheers.android.data.api.SessionControls> = emptyMap(),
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

    private val draft get() = state.value.draft
    private val scope = identity?.let { container.messageSubmissions.scope(it, channelId) }
    private var lastSave: Job? = null

    fun updateDraft(next: ComposerDraft) {
        if (draft == null) return
        _state.update { it.copy(draft = next) }
        persistDraft(next)
    }

    private fun persistDraft(next: ComposerDraft) {
        val key = scope ?: return
        // Writes finish across navigation and retain UI edit order.
        val previous = lastSave
        lastSave = container.appScope.launch {
            previous?.join()
            if (!isCurrent()) return@launch
            try {
                container.submissionOutbox.saveDraft(key, next)
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) {
                if (isCurrent()) _state.update { it.copy(transientError = "Could not save your draft.") }
            }
        }
    }

    fun edit(text: String) { draft?.let { updateDraft(it.edit(text)) } }

    fun toggle(reference: ContextReference) {
        val current = draft ?: return
        val existing = current.references.find { it.reference == reference }
        updateDraft(current.copy(references = if (existing == null) current.references + DraftReference(reference)
            else current.references - existing))
    }

    fun loadChoices() = changeSessions { }

    fun createSession(bot: com.cheers.android.data.api.ChannelMemberDto) = changeSessions {
        val session = newSession(channelId, bot.memberId)
        if (isCurrent()) {
            val choice = session.choice(bot.memberId, bot.displayName ?: bot.username ?: bot.memberId)
            draft?.let { updateDraft(it.copy(target = choice.target)) }
        }
    }

    fun makePrimary(choice: SessionChoice) = changeSessions {
        makePrimary(channelId, choice.target.botId, choice.target.sessionId)
    }

    fun closeSession(choice: SessionChoice) = changeSessions {
        closeSession(channelId, choice.target.botId, choice.target.sessionId)
        if (isCurrent()) draft?.takeIf { it.target?.sessionId == choice.target.sessionId }
            ?.let { updateDraft(it.copy(target = null)) }
    }

    fun loadSettings() = changeSessions(settings = true) { }

    fun configure(choice: SessionChoice, option: String?, value: String) = changeSessions(settings = true) {
        val target = choice.target
        check(sessions(channelId, target.botId).sessions.any { it.id == target.sessionId && it.primary == true }) {
            "The primary Session changed. Refresh settings."
        }
        val fields = if (option == null) mapOf("mode" to value) else mapOf("config_id" to option, "value" to value)
        configure(channelId, target.botId, target.sessionId, if (option == null) "mode" else "config-option", fields)
    }

    private fun changeSessions(settings: Boolean = false, change: suspend CheersApi.() -> Unit) {
        if (_state.value.loadingChoices) return
        _state.update { it.copy(loadingChoices = true, choicesError = null, choices = emptyList(), controls = emptyMap()) }
        viewModelScope.launch {
            try {
                val api = scopedApi()
                api.change()
                val choices = api.sessionChoices(channelId)
                val controls = if (settings) choices.filter { it.primary }.associate {
                    it.target.botId to api.controls(channelId, it.target.botId)
                } else emptyMap()
                if (!isCurrent()) return@launch
                _state.update { it.copy(choices = choices, controls = controls) }
                draft?.let { current ->
                    val refreshed = choices.find { it.target.sessionId == current.target?.sessionId }?.target
                    if (refreshed != null && refreshed != current.target) updateDraft(current.copy(target = refreshed))
                }
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) {
                if (isCurrent()) _state.update { it.copy(choicesError = e.userMessage(json)) }
            } finally { _state.update { it.copy(loadingChoices = false) } }
        }
    }

    suspend fun search(query: String, before: String?) =
        scopedApi().listMessages(channelId, before = before, query = query, limit = 50)
            .also { check(isCurrent()) }

    fun describe(e: Exception) = e.userMessage(json)

    fun retryLoad() {
        if (identity == null || state.value.loading) return
        _state.update { it.copy(fatalError = null, loading = true) }
        viewModelScope.launch { initialLoad() }
    }

    fun upload(resolver: android.content.ContentResolver, uri: android.net.Uri) {
        if (_state.value.uploading) return
        _state.update { it.copy(uploading = true) }
        viewModelScope.launch {
            try {
                val file = scopedApi().attach(channelId, resolver, uri)
                if (!isCurrent()) return@launch
                val current = draft ?: return@launch
                if (current.files.none { it.id == file.id }) updateDraft(current.copy(files = current.files + file))
            } catch (e: CancellationException) { throw e
            } catch (e: Exception) {
                if (isCurrent()) _state.update { it.copy(transientError = e.userMessage(json)) }
            } finally { _state.update { it.copy(uploading = false) } }
        }
    }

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

    fun refreshMembers() { viewModelScope.launch { loadMembers() } }

    private suspend fun loadMembers() {
        try {
            val members = scopedApi().listMembers(channelId)
            if (isCurrent()) _state.update { it.copy(memberCount = members.size, members = members, membersError = null) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (isCurrent()) _state.update { it.copy(membersError = e.userMessage(json)) }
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

    private fun confirmed(message: MessageDto, submitted: ComposerDraft?) {
        val remaining = if (submitted == null) draft else draft?.confirmed(submitted)
        _state.update {
            it.copy(draft = remaining, messages = upsert(it.messages, message),
                pendingSubmission = null, consentReview = emptyList(), submissionError = null)
        }
        remaining?.let(::persistDraft)
    }

    fun send() {
        val original = draft ?: return
        val text = original.text.trim()
        val account = identity ?: return
        if (text.isEmpty() || _state.value.sending || _state.value.uploading) return
        _state.update { it.copy(sending = true, submissionError = null) }
        viewModelScope.launch {
            try {
                lastSave?.join()
                original.target?.let { target ->
                    val sessions = scopedApi().sessions(channelId, target.botId).sessions
                    check(sessions.any { it.id == target.sessionId && it.status != "closed" }) {
                        "Session unavailable. Choose a Session or select Auto."
                    }
                }
                if (!isCurrent()) return@launch
                val sent = container.messageSubmissions.send(account, channelId, original.request(), original.text, original)
                if (!isCurrent()) return@launch
                // An identical retry can belong to a previous edit. Reconcile its persisted owner.
                confirmed(sent.message, sent.pending.composer)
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
                if (draft == null) {
                    val saved = container.submissionOutbox.draft(requireNotNull(scope))
                    if (!isCurrent()) return@launch
                    val restored = saved ?: pending?.composer ?: ComposerDraft(text = pending?.draft.orEmpty())
                    _state.update { it.copy(draft = restored) }
                }
                val recovered = container.messageSubmissions.recover(account, channelId, reviewed, expectedID ?: pending?.id)
                if (recovered != null && isCurrent()) {
                    confirmed(recovered.message, recovered.pending.composer)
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
        val reviewed = _state.value.pendingSubmission ?: return
        val reviewedID = reviewed.id
        val account = identity ?: return
        if (notices.isEmpty() || _state.value.sending) return
        _state.update { it.copy(sending = true) }
        viewModelScope.launch {
            var approved = false
            try {
                check(container.messageSubmissions.pending(account, channelId) == reviewed) {
                    "The saved request changed. Check the original send again."
                }
                for (notice in notices) {
                    check(notice.botId.isNotBlank() && notice.policyVersion.isNotBlank()) { "The consent notice is incomplete." }
                    val grant = try {
                        scopedApi().grantAiConsent(channelId, notice.botId, ConsentGrant(notice.policyVersion))
                    } catch (e: retrofit2.HttpException) {
                        if (e.code() != 409) throw e
                        // A stale disclosure cannot authorize a retry. Reload only the
                        // Bots named in this refusal and require a new explicit review.
                        val latest = scopedApi().disclosures(channelId)
                        val updated = notices.map { previous ->
                            val current = latest.single { it.id == previous.botId }
                            AIDataDisclosure.newBuilder().setBotId(current.id).setBotName(current.name)
                                .setPolicyVersion(current.version).apply {
                                    current.provider?.let(::setProviderName)
                                    current.privacy?.let(::setPrivacyUrl)
                                    current.use?.let(::setDataUse)
                                }.build()
                        }
                        if (isCurrent()) _state.update { it.copy(consentReview = updated,
                            submissionError = "Sharing policy changed. Review again.") }
                        return@launch
                    }
                    check(grant.consented && (grant.version == null || grant.version == notice.policyVersion)) {
                        "Sharing was not confirmed. Review the policy again."
                    }
                }
                check(container.messageSubmissions.pending(account, channelId) == reviewed) {
                    "The refusal changed. Check the original send again."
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

    // The v1 endpoint marks the whole channel. Only use it at the visible,
    // final tail. Never infer a read from a REST response or socket frame.
    fun visibleTail(id: String?) {
        markReadJob?.cancel()
        if (id == null) return
        markReadJob = viewModelScope.launch {
            delay(500)
            val last = state.value.messages.lastOrNull() ?: return@launch
            if (last.msgId != id || last.channelSeq == null || last.isPartial) return@launch
            try {
                scopedApi().markRead(channelId)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Best effort. An explicit mark-read action can retry.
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
