package com.cheers.android.ui.conversations

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import com.cheers.android.ui.components.CheersTextAction
import com.cheers.android.ui.components.CheersIconButton
import com.cheers.android.ui.components.CheersItemRow
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

data class Recipient(val id: String, val name: String, val bot: Boolean)
enum class RowAction { Read, Mute, Leave }
private enum class New(val title: String) {
    Workspace("New workspace"), Channel("New channel"), Direct("New direct message")
}

@Composable
fun CreateMenu(vm: ConversationsViewModel, workspace: String?, open: (String, String, Boolean) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    var mode by rememberSaveable { mutableStateOf<New?>(null) }
    Box {
        CheersIconButton(onClick = { menu = true }) { Icon(Icons.Filled.Add, "Create") }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            New.entries.forEach { option ->
                DropdownMenuItem(text = { Text(option.title) }, onClick = { menu = false; mode = option })
            }
        }
    }
    val selected = mode ?: return
    var name by rememberSaveable { mutableStateOf("") }
    var privateChannel by rememberSaveable { mutableStateOf(false) }
    var voice by rememberSaveable { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var recipients by remember { mutableStateOf<List<Recipient>?>(null) }
    val scope = rememberCoroutineScope()
    fun perform(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = null
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = vm.errorText(e) }
            finally { busy = false }
        }
    }
    fun create(recipient: Recipient? = null) = perform {
        if (selected == New.Workspace) vm.createWorkspace(name)
        else {
            val row = vm.createConversation(name, privateChannel, voice, recipient)
            open(row.channelId, if (row.isDm) row.title else "#${row.title}", row.isDm)
        }
        mode = null
    }
    fun load() = perform { recipients = vm.recipients() }
    LaunchedEffect(selected) { if (selected == New.Direct) load() }
    AlertDialog(onDismissRequest = { if (!busy) mode = null }, title = { Text(selected.title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                if (busy) LinearProgressIndicator()
                if (selected == New.Direct) {
                    if (recipients == null && !busy) CheersTextAction("Retry", onClick = { load() })
                    if (recipients?.isEmpty() == true) Text("No friends or bots available")
                    recipients.orEmpty().forEach { recipient ->
                        CheersItemRow(title = recipient.name, subtitle = if (recipient.bot) "Bot" else "Friend",
                            onClick = if (busy) null else ({ create(recipient) }))
                    }
                } else {
                    if (selected == New.Channel && workspace != null) Text(workspace)
                    OutlinedTextField(name, { name = it }, enabled = !busy, singleLine = true, label = { Text("Name") })
                    if (selected == New.Channel) {
                        Option("Private", privateChannel, !busy) { privateChannel = it }
                        Option("Voice room", voice, !busy) { voice = it }
                    }
                }
            }
        }, confirmButton = {
            if (selected != New.Direct) CheersTextAction("Create", enabled = !busy && name.isNotBlank(), onClick = { create() })
        }, dismissButton = { CheersTextAction("Cancel", enabled = !busy, onClick = { mode = null }) })
}

@Composable
private fun Option(label: String, checked: Boolean, enabled: Boolean, change: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Switch(checked, change, enabled = enabled, modifier = Modifier.semantics { contentDescription = label })
    }
}

@Composable
fun ConversationMenu(row: ConversationRow, act: (ConversationRow, RowAction) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    var confirm by remember { mutableStateOf(false) }
    Box {
        CheersIconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "Options for ${row.title}") }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            if (row.muted != null) DropdownMenuItem(text = { Text(if (row.muted) "Unmute" else "Mute") },
                onClick = { menu = false; act(row, RowAction.Mute) })
            DropdownMenuItem(text = { Text("Mark as read") }, onClick = { menu = false; act(row, RowAction.Read) })
            if (!row.isDm) DropdownMenuItem(text = { Text("Leave channel") }, onClick = { menu = false; confirm = true })
        }
    }
    if (confirm) AlertDialog(onDismissRequest = { confirm = false }, title = { Text("Leave ${row.title}?") },
        confirmButton = { CheersTextAction("Leave", onClick = { confirm = false; act(row, RowAction.Leave) }) },
        dismissButton = { CheersTextAction("Cancel", onClick = { confirm = false }) })
}
