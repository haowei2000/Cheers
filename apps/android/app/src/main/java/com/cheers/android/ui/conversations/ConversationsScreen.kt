package com.cheers.android.ui.conversations

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Tag
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import com.cheers.android.ui.components.CheersTextAction
import com.cheers.android.ui.components.CheersIconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import com.cheers.android.ui.components.CheersNavigationAction
import com.cheers.android.ui.components.CheersNavigationButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.OutlinedTextField
import androidx.activity.compose.BackHandler
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.cheers.android.di.AppContainer
import com.cheers.android.ui.components.BotPill
import com.cheers.android.ui.components.CheersAvatar
import com.cheers.android.ui.components.CheersItemChip
import com.cheers.android.ui.components.CheersItemRow
import com.cheers.android.ui.components.SectionHeader
import com.cheers.android.ui.components.UnreadBadge
import com.cheers.android.ui.theme.LocalCheersColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConversationsScreen(
    container: AppContainer,
    onOpenConversation: (channelId: String, title: String, isDm: Boolean) -> Unit,
) {
    val vm: ConversationsViewModel = viewModel(factory = ConversationsViewModel.factory(container))
    val state by vm.state.collectAsStateWithLifecycle()
    val cc = LocalCheersColors.current

    // Refresh unread counts / previews whenever we come back from a chat.
    LifecycleResumeEffect(Unit) {
        vm.refresh()
        onPauseOrDispose { }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Chats", style = MaterialTheme.typography.titleMedium) },
                actions = {
                    (state as? ConversationsUiState.Ready)?.let { ready ->
                        val workspace = ready.workspaces.firstOrNull {
                            it.workspaceId == ready.selectedWorkspaceId || (ready.selectedWorkspaceId == null && it.isPersonal)
                        }
                        CreateMenu(vm, workspace?.name, onOpenConversation)
                    }
                    CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::refresh)
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.background,
                ),
            )
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { inner ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(inner),
        ) {
            when (val s = state) {
                ConversationsUiState.Loading -> {
                    CircularProgressIndicator(
                        modifier = Modifier
                            .align(Alignment.Center)
                            .size(28.dp),
                        strokeWidth = 3.dp,
                    )
                }
                is ConversationsUiState.Error -> {
                    Column(
                        modifier = Modifier
                            .align(Alignment.Center)
                            .padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            s.message,
                            color = cc.danger,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Spacer(Modifier.height(12.dp))
                        Text(
                            "Tap to retry",
                            color = cc.textMuted,
                            style = MaterialTheme.typography.labelLarge,
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .clickable { vm.refresh() }
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                        )
                    }
                }
                is ConversationsUiState.Ready -> ConversationList(
                    state = s,
                    onSelectWorkspace = vm::selectWorkspace,
                    act = vm::act,
                    onOpenConversation = onOpenConversation,
                )
            }
        }
    }
}

@Composable
private fun ConversationList(
    state: ConversationsUiState.Ready,
    onSelectWorkspace: (String?) -> Unit,
    act: (ConversationRow, RowAction) -> Unit,
    onOpenConversation: (channelId: String, title: String, isDm: Boolean) -> Unit,
) {
    val cc = LocalCheersColors.current
    Column(modifier = Modifier.fillMaxSize()) {
        var query by rememberSaveable { mutableStateOf("") }
        val term = query.trim()
        val rows = state.rows.filter { term.isEmpty() || it.title.contains(term, true) ||
            it.preview?.contains(term, true) == true }
        BackHandler(query.isNotEmpty()) { query = "" }
        OutlinedTextField(value = query, onValueChange = { query = it }, singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            placeholder = { Text("Search chats") },
            trailingIcon = {
                if (query.isNotEmpty()) CheersTextAction("Clear", onClick = { query = "" })
            })
        state.refreshError?.let { Text(it, color = cc.danger, modifier = Modifier.padding(16.dp)) }
        if (state.workspaces.isNotEmpty()) {
            LazyRow(
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                item { CheersItemChip("All", state.selectedWorkspaceId == null, { onSelectWorkspace(null) }) }
                items(count = state.workspaces.size, key = { state.workspaces[it].workspaceId }) { i ->
                    val ws = state.workspaces[i]
                    val selected = ws.workspaceId == state.selectedWorkspaceId
                    CheersItemChip(
                        label = ws.name,
                        selected = selected,
                        onClick = { onSelectWorkspace(ws.workspaceId) },
                    )
                }
            }
            HorizontalDivider(color = cc.border, thickness = 1.dp)
        }

        LazyColumn(modifier = Modifier.fillMaxSize()) {
            items(count = rows.size, key = { rows[it].channelId }) { index ->
                val row = rows[index]
                ConversationRowItem(row, act) {
                    onOpenConversation(row.channelId, if (row.isDm) row.title else "#${row.title}", row.isDm)
                }
            }
            if (rows.isEmpty()) {
                item(key = "empty") {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 48.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            if (term.isEmpty()) "No conversations yet" else "No matching chats",
                            color = cc.textFaint,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ConversationRowItem(
    row: ConversationRow,
    act: (ConversationRow, RowAction) -> Unit,
    onClick: () -> Unit,
) {
    val cc = LocalCheersColors.current
    CheersItemRow(
        title = row.title,
        subtitle = row.preview ?: " ",
        onClick = onClick,
        leading = {
          if (row.isDm) {
            CheersAvatar(id = row.avatarSeed, name = row.title, size = 48.dp)
          } else {
            Box(
                modifier = Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .background(cc.chipBg),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.Filled.Tag,
                    contentDescription = null,
                    tint = cc.textSecondary,
                    modifier = Modifier.size(22.dp),
                )
            }
          }
        },
        status = if (row.previewIsBot) {
            { BotPill() }
        } else null,
        criticalStatus = if (row.unread > 0) {
            { UnreadBadge(count = row.unread) }
        } else null,
        trailing = {
            Column(horizontalAlignment = Alignment.End) {
                if (row.timeLabel.isNotEmpty()) Text(row.timeLabel, style = MaterialTheme.typography.labelSmall, color = cc.textFaint)
                ConversationMenu(row, act)
            }
        },
        modifier = Modifier.padding(horizontal = 4.dp),
    )
}
