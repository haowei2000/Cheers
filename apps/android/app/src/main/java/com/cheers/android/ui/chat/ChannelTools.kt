package com.cheers.android.ui.chat

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.cheers.android.data.api.MessageDto
import com.cheers.android.ui.components.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay

private enum class ChannelPanel { Search, Members }

@Composable
fun ChannelTools(vm: ChatViewModel, state: ChatUiState, jump: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    var panel by remember { mutableStateOf<ChannelPanel?>(null) }
    CheersIconButton(onClick = { panel = ChannelPanel.Search }) { Icon(Icons.Filled.Search, "Search messages") }
    Box {
        CheersIconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "Channel options") }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DropdownMenuItem(text = { Text("Members") }, onClick = {
                menu = false
                panel = ChannelPanel.Members
                vm.refreshMembers()
            })
            DropdownMenuItem(text = { Text("Artifacts") }, onClick = { menu = false; vm.artifacts.show() })
        }
    }
    val current = panel ?: return
    AlertDialog(onDismissRequest = { panel = null },
        title = { Text(if (current == ChannelPanel.Members) "Members" else "Search messages") },
        text = {
            if (current == ChannelPanel.Members) {
                LazyColumn {
                    state.membersError?.let {
                        item {
                            Text(it)
                            CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::refreshMembers)
                        }
                    }
                    items(state.members) { member ->
                        CheersItemRow(title = member.displayName ?: member.username ?: member.memberId,
                            subtitle = member.role, status = { if (member.memberType == "bot") BotPill() })
                    }
                }
            } else SearchMessages(vm) { panel = null; jump(it) }
        }, confirmButton = { TextButton(onClick = { panel = null }) { Text("Close") } })
}

@Composable
private fun SearchMessages(vm: ChatViewModel, jump: (String) -> Unit) {
    var query by remember { mutableStateOf("") }
    var retry by remember { mutableIntStateOf(0) }
    var before by remember(query) { mutableStateOf<String?>(null) }
    var results by remember(query) { mutableStateOf<List<MessageDto>>(emptyList()) }
    var loading by remember { mutableStateOf(false) }
    var more by remember(query) { mutableStateOf(false) }
    var error by remember(query) { mutableStateOf<String?>(null) }
    LaunchedEffect(query, before, retry) {
        if (query.isBlank()) return@LaunchedEffect
        loading = true
        error = null
        try {
            delay(250)
            val page = vm.search(query.trim(), before)
            results = (results + page.messages).distinctBy { it.msgId }.sortedByDescending { it.channelSeq }
            more = page.meta.hasMoreBefore && page.messages.isNotEmpty() && results.lastOrNull()?.msgId != before
        } catch (e: CancellationException) { throw e
        } catch (e: Exception) { error = vm.describe(e) }
        finally { loading = false }
    }
    Column {
        OutlinedTextField(query, { query = it }, singleLine = true, label = { Text("Message text") })
        if (loading) LinearProgressIndicator()
        error?.let {
            Text(it, color = MaterialTheme.colorScheme.error)
            CheersNavigationButton(CheersNavigationAction.Refresh, onClick = { retry++ })
        }
        if (results.isEmpty() && query.isNotBlank() && !loading && error == null) Text("No results")
        LazyColumn(Modifier.heightIn(max = 400.dp)) {
            items(results, key = { it.msgId }) { message ->
                CheersItemRow(title = message.senderName ?: "Message", subtitle = message.content,
                    onClick = { jump(message.msgId) })
            }
            if (more && !loading && error == null) item {
                CheersContentActionButton(CheersContentAction.LoadMore) { before = results.last().msgId }
            }
        }
    }
}
