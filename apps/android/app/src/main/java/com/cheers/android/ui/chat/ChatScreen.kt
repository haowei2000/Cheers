package com.cheers.android.ui.chat

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.material.icons.filled.Folder
import com.cheers.android.data.api.ChannelArtifact
import com.cheers.android.data.api.artifactReferences
import com.cheers.android.ui.components.CheersSendButton
import com.cheers.android.ui.components.CheersNavigationAction
import com.cheers.android.ui.components.CheersNavigationButton
import com.cheers.android.ui.components.CheersItemRow
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.StartOffset
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Tag
import androidx.compose.material3.AlertDialog
import com.cheers.android.ui.components.CheersContentAction
import com.cheers.android.ui.components.CheersContentActionButton
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.cheers.android.data.api.MessageDto
import com.cheers.android.ui.MobileViewModel
import com.cheers.android.ui.ApprovalRow
import com.cheers.android.data.ws.ConnectionStatus
import com.cheers.android.di.AppContainer
import com.cheers.android.ui.components.BotPill
import com.cheers.android.ui.components.CheersAvatar
import com.cheers.android.ui.components.LocalPresentationLevel
import com.cheers.android.ui.components.PresentationLevel
import com.cheers.android.ui.theme.cheersReadingStyle
import com.cheers.android.ui.theme.LocalCheersColors
import com.cheers.android.ui.theme.avatarColorFor
import com.cheers.android.util.Format
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive

// ── List model ──────────────────────────────────────────────────────────────

private val SYSTEM_TYPES = setOf("routing", "announcement", "notification")

private val CHEERS_LINK = Regex("""cheers:(?:artifact|desk|inbox)/[^\s<>()\[\]`]+""")

private sealed interface ChatItem {
    val key: String

    data class DayMarker(val label: String, override val key: String) : ChatItem

    data class Approval(val message: MessageDto, override val key: String) : ChatItem

    data class SystemNote(val text: String, override val key: String) : ChatItem

    data class Bubble(
        val message: MessageDto,
        val isOwn: Boolean,
        val isBot: Boolean,
        val firstOfGroup: Boolean,
        val lastOfGroup: Boolean,
        val showSenderName: Boolean,
        val showAvatar: Boolean,
        val isDeleted: Boolean,
        val isTyping: Boolean,
        override val key: String,
    ) : ChatItem
}

private fun groupKey(m: MessageDto): String = "${m.senderType}:${m.senderId}"

private fun isSystemLike(m: MessageDto): Boolean =
    m.msgType in SYSTEM_TYPES || m.msgType == "permission"

/** Lenient: a missing created_at (in-flight placeholder) never breaks a group. */
private fun sameDayLenient(a: MessageDto, b: MessageDto): Boolean {
    if (a.createdAt == null || b.createdAt == null) return true
    return Format.sameDay(a.createdAt, b.createdAt)
}

private fun buildItems(state: ChatUiState): List<ChatItem> {
    val msgs = state.messages
    val n = msgs.size
    if (n == 0) return emptyList()

    // Pass 1: group starts (sender change / day change / prev deleted or system).
    val firstOf = BooleanArray(n)
    for (i in 0 until n) {
        val m = msgs[i]
        val prev = msgs.getOrNull(i - 1)
        firstOf[i] = prev == null ||
            isSystemLike(prev) ||
            prev.msgId in state.deletedIds ||
            groupKey(prev) != groupKey(m) ||
            !sameDayLenient(prev, m)
    }

    // Pass 2: emit items with day markers (keyed by epoch day — unique
    // across years, unlike the human label).
    val items = ArrayList<ChatItem>(n + 8)
    var lastEpochDay: Long? = null
    for (i in 0 until n) {
        val m = msgs[i]
        val epochDay = Format.epochDay(m.createdAt)
        if (epochDay != null && epochDay != lastEpochDay) {
            items.add(ChatItem.DayMarker(Format.dayLabel(m.createdAt), "day-$epochDay"))
            lastEpochDay = epochDay
        }
        if (isSystemLike(m)) {
            if (m.msgType == "permission" && m.contentData != null && !m.isDeleted && m.msgId !in state.deletedIds) {
                items.add(ChatItem.Approval(m, m.msgId))
            } else items.add(ChatItem.SystemNote(if (m.isDeleted || m.msgId in state.deletedIds) "Deleted" else m.content, "sys-${m.msgId}"))
            continue
        }
        val isOwn = m.senderType == "user" &&
            m.senderId != null &&
            m.senderId == state.currentUserId
        val lastOfGroup = i == n - 1 || firstOf[i + 1] || isSystemLike(msgs[i + 1])
        val isDeleted = m.isDeleted || m.msgId in state.deletedIds
        items.add(
            ChatItem.Bubble(
                message = m,
                isOwn = isOwn,
                isBot = m.senderType == "bot",
                firstOfGroup = firstOf[i],
                lastOfGroup = lastOfGroup,
                showSenderName = firstOf[i] && !isOwn && !state.isDm,
                showAvatar = !isOwn && lastOfGroup,
                isDeleted = isDeleted,
                isTyping = m.isPartial && m.content.isEmpty() && m.senderType == "bot",
                key = m.msgId,
            ),
        )
    }
    return items
}

// ── Screen ──────────────────────────────────────────────────────────────────

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(
    container: AppContainer,
    channelId: String,
    title: String,
    isDm: Boolean,
    onBack: () -> Unit,
    mobile: MobileViewModel = viewModel(factory = MobileViewModel.factory(container)),
) {
    val vm: ChatViewModel = viewModel(
        factory = ChatViewModel.factory(container, channelId, title, isDm),
    )
    val state by vm.state.collectAsStateWithLifecycle()
    val draft = state.draft
    val artifacts by vm.artifacts.state.collectAsStateWithLifecycle()
    var jump by remember { mutableStateOf<String?>(null) }
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    var selectedMessage by remember { mutableStateOf<MessageDto?>(null) }
    selectedMessage?.let { message ->
        MessageActions(vm, channelId, message) { selectedMessage = null }
    }
    val context = LocalContext.current
    val clipboard = LocalClipboardManager.current
    var exportTarget by remember { mutableStateOf<ChannelArtifact?>(null) }
    val saveFile = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val target = exportTarget
        exportTarget = null
        if (uri != null && target != null) vm.saveArtifact(target) { context.contentResolver.openOutputStream(uri) }
    }
    ArtifactLibrary(
        state = artifacts,
        saving = state.savingArtifact,
        saveStatus = state.artifactSaveStatus,
        onBack = {
            if (artifacts.selected != null || artifacts.opening) { vm.artifacts.backToList(); vm.artifacts.refresh() }
            else vm.artifacts.close()
        },
        onRefresh = vm.artifacts::refresh,
        onMore = vm.artifacts::more,
        onOpen = vm.artifacts::open,
        onContext = { artifact ->
            val ref = com.cheers.android.data.api.ContextReference("channel.artifacts.read",
                kotlinx.serialization.json.buildJsonObject {
                    put("artifact_id", kotlinx.serialization.json.JsonPrimitive(artifact.artifactId))
                    put("channel_id", kotlinx.serialization.json.JsonPrimitive(channelId))
                }, artifact.title)
            if (vm.state.value.draft?.references?.none { it.reference == ref } == true) vm.toggle(ref)
            vm.artifacts.close()
        },
        onCopy = { clipboard.setText(AnnotatedString(it)) },
        onSave = {
            exportTarget = it
            saveFile.launch(it.title.substringAfterLast('/').substringAfterLast('\\'))
        },
    )
    val cc = LocalCheersColors.current
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(state.transientError) {
        val err = state.transientError
        if (err != null) {
            snackbarHostState.showSnackbar(err)
            vm.clearTransientError()
        }
    }

    if (state.consentReview.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = { if (!state.sending) vm.cancelConsentReview() },
            title = { Text("Share this conversation with AI?") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Allow the listed providers to receive this conversation for the original send.")
                    for (notice in state.consentReview) {
                        Text(notice.botName, style = MaterialTheme.typography.titleSmall)
                        if (notice.hasProviderName()) Text(notice.providerName)
                        if (notice.hasDataUse()) Text(notice.dataUse)
                        Text("Policy: ${notice.policyVersion}")
                        if (notice.hasPrivacyUrl()) {
                            val privacy = notice.privacyUrl
                            Text(buildAnnotatedString {
                                if (privacy.startsWith("https://")) withLink(LinkAnnotation.Url(privacy)) { append("Privacy policy") }
                                else append(privacy)
                            })
                        }
                    }
                }
            },
            confirmButton = { CheersContentActionButton(CheersContentAction.Approve, enabled = !state.sending, onClick = vm::approveConsent) },
            dismissButton = { CheersContentActionButton(CheersContentAction.Cancel, enabled = !state.sending, onClick = vm::cancelConsentReview) },
        )
    }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    CheersNavigationButton(CheersNavigationAction.Back, onClick = onBack)

                },
                title = { ChatTitle(state = state, isDm = isDm, channelId = channelId) },
                actions = { ChannelTools(vm, state) { jump = it } },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.background,
                ),
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
        containerColor = MaterialTheme.colorScheme.background,
    ) { inner ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(inner)
                .consumeWindowInsets(inner)
                .imePadding(),
        ) {
            when {
                state.fatalError != null -> {
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(
                                state.fatalError.orEmpty(),
                                color = cc.danger,
                                style = MaterialTheme.typography.bodyMedium,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.padding(24.dp),
                            )
                            CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::retryLoad)
                        }
                    }
                }
                state.loading -> {
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(28.dp),
                            strokeWidth = 3.dp,
                        )
                    }
                }
                else -> {
                    MessageListPane(
                        mobile = mobile,
                        jump = jump,
                        finishJump = { jump = null },
                        state = state,
                        onLoadOlder = vm::loadOlder,
                        onMessage = { selectedMessage = it },
                        onVisibleTail = vm::visibleTail,
                        obscured = artifacts.visible || state.consentReview.isNotEmpty(),
                        onOpenArtifact = vm.artifacts::open,
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth(),
                    )
                }
            }

            if (state.pendingSubmission != null || state.submissionError != null) {
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text(
                        state.submissionError ?: if (state.pendingSubmission?.receipt != null) "Sent. Loading the message…" else "Checking the original send…",
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    if (state.pendingSubmission != null) {
                        Row {
                            if (state.pendingSubmission?.terminalCode in setOf("SUBMISSION_DELETED", "SUBMISSION_EXPIRED")) {
                                CheersContentActionButton(CheersContentAction.Dismiss, enabled = !state.sending, onClick = vm::dismissDeletedSubmission)
                            } else if (state.pendingSubmission?.terminalCode == null) {
                                CheersContentActionButton(CheersContentAction.Retry, enabled = !state.sending, onClick = vm::retrySubmission)
                            }
                        }
                    }
                }
            }
            if (state.fatalError == null) draft?.let { ComposerTools(vm, it, state) }
            if (draft != null) Composer(
                tools = { ComposerMenu(vm, channelId, draft, state) },
                draft = draft.text,
                sending = state.sending || state.uploading,
                enabled = state.fatalError == null,
                canSend = !state.targetUnavailable,
                placeholder = "Message ${state.title}",
                onDraftChange = vm::edit,
                onSend = { keyboard?.hide(); vm.send() },
            )
        }
    }
}

@Composable
private fun ChatTitle(state: ChatUiState, isDm: Boolean, channelId: String) {
    val cc = LocalCheersColors.current
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (isDm) {
            CheersAvatar(id = channelId, name = state.title, size = 32.dp)
        } else {
            Box(
                modifier = Modifier
                    .size(32.dp)
                    .clip(CircleShape)
                    .background(cc.chipBg),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Filled.Tag,
                    contentDescription = null,
                    tint = cc.textSecondary,
                    modifier = Modifier.size(16.dp),
                )
            }
        }
        Spacer(Modifier.width(10.dp))
        Column {
            Text(
                text = state.title,
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            val subtitle = when (state.connection) {
                ConnectionStatus.CONNECTING -> "connecting…"
                ConnectionStatus.RECONNECTING -> "reconnecting…"
                ConnectionStatus.OFFLINE -> "offline"
                ConnectionStatus.ONLINE -> buildString {
                    if (state.onlineCount > 0) append("${state.onlineCount} online")
                    if (state.memberCount > 0) {
                        if (isNotEmpty()) append(" · ")
                        append("${state.memberCount} members")
                    }
                }
            }
            if (subtitle.isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (state.connection == ConnectionStatus.ONLINE && state.onlineCount > 0) {
                        Box(
                            modifier = Modifier
                                .size(6.dp)
                                .clip(CircleShape)
                                .background(cc.online),
                        )
                        Spacer(Modifier.width(4.dp))
                    }
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (state.connection == ConnectionStatus.OFFLINE) {
                            cc.danger
                        } else {
                            cc.textMuted
                        },
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

// ── Message list ────────────────────────────────────────────────────────────

@Composable
private fun MessageListPane(
    mobile: MobileViewModel,
    jump: String?,
    finishJump: () -> Unit,
    state: ChatUiState,
    onLoadOlder: () -> Unit,
    onVisibleTail: (String?) -> Unit,
    obscured: Boolean,
    onMessage: (MessageDto) -> Unit,
    onOpenArtifact: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val cc = LocalCheersColors.current
    val items = remember(state.messages, state.deletedIds, state.isDm, state.currentUserId) {
        buildItems(state)
    }
    val reversed = remember(items) { items.asReversed() }
    val listState = rememberLazyListState()
    val maxBubbleWidth: Dp = (LocalConfiguration.current.screenWidthDp * 0.78f).dp

    // Auto-scroll to the newest message when already near the bottom.
    val newestKey = items.lastOrNull()?.key
    LaunchedEffect(newestKey) {
        if (newestKey != null && listState.firstVisibleItemIndex <= 1) {
            listState.animateScrollToItem(0)
        }
    }

    LaunchedEffect(jump, state.loadingOlder, state.hasMoreBefore, state.transientError) {
        if (jump == null) return@LaunchedEffect
        val index = reversed.indexOfFirst { it.key == jump || it.key == "sys-$jump" }
        when {
            index >= 0 -> { listState.scrollToItem(index); finishJump() }
            state.loadingOlder -> Unit
            !state.hasMoreBefore || state.transientError != null -> finishJump()
            else -> onLoadOlder()
        }
    }

    val last = state.messages.lastOrNull()
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, last?.msgId, last?.isPartial, last?.channelSeq, obscured) {
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            try {
                snapshotFlow {
                    val visible = listState.layoutInfo.visibleItemsInfo.any { it.key == newestKey }
                    last?.takeIf { visible && !obscured && !it.isPartial && it.channelSeq != null }?.msgId
                }.collect { onVisibleTail(it) }
            } finally { onVisibleTail(null) }
        }
    }

    // Infinite scroll-up: fetch older pages when the top comes into view.
    LaunchedEffect(listState) {
        snapshotFlow {
            val info = listState.layoutInfo
            val lastVisible = info.visibleItemsInfo.lastOrNull()?.index ?: -1
            info.totalItemsCount > 0 && lastVisible >= info.totalItemsCount - 3
        }
            .distinctUntilChanged()
            .collect { nearTop -> if (nearTop) onLoadOlder() }
    }

    if (items.isEmpty()) {
        Box(modifier = modifier, contentAlignment = Alignment.Center) {
            Text(
                "No messages yet — say hi!",
                color = cc.textFaint,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        return
    }

    LazyColumn(
        state = listState,
        reverseLayout = true,
        verticalArrangement = Arrangement.Top,
        modifier = modifier,
    ) {
        items(count = reversed.size, key = { reversed[it].key }) { i ->
            when (val item = reversed[i]) {
                is ChatItem.DayMarker -> DayMarkerRow(item.label)
                is ChatItem.Approval -> ApprovalRow(item.message, mobile, mobile.state.collectAsStateWithLifecycle().value)
                is ChatItem.SystemNote -> SystemNoteRow(item.text)
                is ChatItem.Bubble -> BubbleRow(item, maxBubbleWidth, onOpenArtifact, onMessage)
            }
        }
        if (state.loadingOlder) {
            item(key = "loading-older") {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 12.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(18.dp),
                        strokeWidth = 2.dp,
                    )
                }
            }
        }
    }
}

@Composable
private fun DayMarkerRow(label: String) {
    val cc = LocalCheersColors.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 10.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = cc.dayChipText,
            modifier = Modifier
                .clip(RoundedCornerShape(10.dp))
                .background(cc.dayChipBg)
                .padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

@Composable
private fun SystemNoteRow(text: String) {
    val cc = LocalCheersColors.current
    Text(
        text = text,
        fontSize = 12.sp,
        color = cc.textMuted,
        textAlign = TextAlign.Center,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 24.dp, vertical = 6.dp),
    )
}

@Composable
private fun BubbleRow(item: ChatItem.Bubble, maxBubbleWidth: Dp, onOpenArtifact: (String) -> Unit, onMessage: (MessageDto) -> Unit) {
    val cc = LocalCheersColors.current
    val presentationLevel = LocalPresentationLevel.current
    val m = item.message
    val shape = RoundedCornerShape(
        topStart = 16.dp,
        topEnd = 16.dp,
        bottomStart = if (!item.isOwn && item.lastOfGroup) 6.dp else 16.dp,
        bottomEnd = if (item.isOwn && item.lastOfGroup) 6.dp else 16.dp,
    )

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(
                start = 12.dp,
                end = 12.dp,
                top = if (item.firstOfGroup) 8.dp else 2.dp,
            ),
        horizontalArrangement = if (item.isOwn) Arrangement.End else Arrangement.Start,
        verticalAlignment = Alignment.Bottom,
    ) {
        if (!item.isOwn) {
            if (item.showAvatar) {
                CheersAvatar(
                    id = m.senderId ?: m.msgId,
                    name = m.senderName,
                    size = 28.dp,
                )
            } else {
                Spacer(Modifier.width(28.dp))
            }
            Spacer(Modifier.width(8.dp))
        }

        Column(
            modifier = Modifier
                .widthIn(max = maxBubbleWidth)
                .clickable(enabled = !item.isDeleted && !item.isTyping && !m.isPartial,
                    onClickLabel = "Message actions") { onMessage(m) }
                .clip(shape)
                .background(if (item.isOwn) cc.bubbleOwn else cc.bubbleOther)
                .padding(horizontal = 14.dp, vertical = 8.dp),
        ) {
            if (item.showSenderName) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = m.senderName ?: "Unknown",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = avatarColorFor(m.senderId ?: m.msgId),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (item.isBot) {
                        Spacer(Modifier.width(6.dp))
                        BotPill()
                    }
                }
                Spacer(Modifier.height(2.dp))
            }

            when {
                item.isDeleted -> {
                    Text(
                        text = "This message was deleted",
                        style = MaterialTheme.typography.bodyMedium,
                        fontStyle = FontStyle.Italic,
                        color = if (item.isOwn) cc.timestampOnOwn else cc.textFaint,
                    )
                }
                item.isTyping -> TypingDots(
                    color = if (item.isOwn) cc.onBubbleOwn else cc.textMuted,
                )
                else -> {
                    if (m.content.isNotEmpty()) {
                        Text(
                            text = remember(m.content, onOpenArtifact) {
                                buildAnnotatedString {
                                    append(m.content)
                                    CHEERS_LINK.findAll(m.content).forEach { match ->
                                        addLink(LinkAnnotation.Clickable(
                                            tag = match.value,
                                            styles = TextLinkStyles(style = SpanStyle(textDecoration = TextDecoration.Underline)),
                                            linkInteractionListener = { onOpenArtifact(match.value) },
                                        ), match.range.first, match.range.last + 1)
                                    }
                                }
                            },
                            style = cheersReadingStyle(m.content),
                            color = if (item.isOwn) cc.onBubbleOwn else cc.onBubbleOther,
                        )
                    }
                    m.files.forEach { file ->
                        CheersItemRow(title = file.originalFilename.ifBlank { "File" },
                            leading = { Icon(Icons.Filled.AttachFile, null) },
                            onClick = { onOpenArtifact("cheers:inbox/${file.fileId}") })
                    }
                    artifactReferences(m.contentData).forEach { reference ->
                        CheersItemRow(title = reference.title,
                            leading = { Icon(Icons.Filled.Folder, null) },
                            onClick = { onOpenArtifact(reference.uri) })
                    }
                }
            }

            if (presentationLevel != PresentationLevel.Minimal && !item.isTyping && !item.isDeleted) {
                val stamp = Format.clockTime(m.createdAt)
                if (stamp.isNotEmpty()) {
                    Row(
                        modifier = Modifier.align(Alignment.End).padding(top = 2.dp),
                    ) {
                        Text(
                            text = stamp,
                            style = MaterialTheme.typography.labelSmall,
                            color = if (item.isOwn) cc.timestampOnOwn else cc.textMuted,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TypingDots(color: Color) {
    val transition = rememberInfiniteTransition(label = "typing")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.padding(vertical = 4.dp),
    ) {
        repeat(3) { i ->
            val alpha by transition.animateFloat(
                initialValue = 0.25f,
                targetValue = 1f,
                animationSpec = infiniteRepeatable(
                    animation = tween(durationMillis = 600),
                    repeatMode = RepeatMode.Reverse,
                    initialStartOffset = StartOffset(i * 150),
                ),
                label = "dot$i",
            )
            Box(
                modifier = Modifier
                    .padding(horizontal = 2.dp)
                    .size(6.dp)
                    .clip(CircleShape)
                    .background(color.copy(alpha = alpha)),
            )
        }
    }
}

// ── Composer ────────────────────────────────────────────────────────────────

@Composable
private fun Composer(
    tools: @Composable () -> Unit,
    draft: String,
    sending: Boolean,
    enabled: Boolean,
    canSend: Boolean,
    placeholder: String,
    onDraftChange: (String) -> Unit,
    onSend: () -> Unit,
) {
    val cc = LocalCheersColors.current
    var focused by remember { mutableStateOf(false) }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.background)
            .padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 12.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        if (enabled) tools()
        Box(
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(12.dp))
                .background(cc.composerBg)
                .border(
                    width = 1.dp,
                    color = if (focused) cc.composerBorderFocused else cc.composerBorder,
                    shape = RoundedCornerShape(12.dp),
                )
                .padding(horizontal = 12.dp, vertical = 10.dp),
        ) {
            BasicTextField(
                value = draft,
                onValueChange = onDraftChange,
                enabled = enabled,
                textStyle = MaterialTheme.typography.bodyMedium.copy(
                    color = MaterialTheme.colorScheme.onBackground,
                ),
                cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 22.dp, max = 132.dp)
                    .onFocusChanged { focused = it.isFocused },
                decorationBox = { innerTextField ->
                    Box {
                        if (draft.isEmpty()) {
                            Text(
                                text = placeholder,
                                style = MaterialTheme.typography.bodyMedium,
                                color = cc.textMuted,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        innerTextField()
                    }
                },
            )
        }

        Spacer(Modifier.width(10.dp))

        CheersSendButton(enabled = enabled && canSend && draft.isNotBlank(), sending = sending, onClick = onSend)
    }
}
