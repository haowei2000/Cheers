package com.cheers.android.ui.chat

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.AlternateEmail
import androidx.compose.material3.Icon
import com.cheers.android.data.submissions.DraftMention
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.cheers.android.data.api.MessageDto
import com.cheers.android.data.submissions.ComposerDraft
import com.cheers.android.data.submissions.DraftReply
import com.cheers.android.ui.components.*

private enum class Picker { Options, Session, Context, Mention, Models }

@Composable
fun ComposerTools(vm: ChatViewModel, draft: ComposerDraft, state: ChatUiState) {
    if (draft.references.isEmpty() && draft.reply == null && draft.files.isEmpty() &&
        draft.target == null && !state.uploading) return
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        draft.target?.let { target ->
            CheersItemChip("${target.label} ×", true, { vm.updateDraft(draft.copy(target = null)) })
        }
        if (state.uploading) CircularProgressIndicator()
        draft.reply?.let { reply ->
            CheersItemChip("Reply to ${reply.label} ×", true, { vm.updateDraft(draft.copy(reply = null)) })
        }
        draft.references.forEach { item ->
            CheersItemChip("${item.reference.label} ×", true, { vm.toggle(item.reference) })
        }
        draft.files.forEach { file ->
            CheersItemChip("${file.name} ×", true, { vm.updateDraft(draft.copy(files = draft.files - file)) })
        }
    }
}

@Composable
fun ComposerMenu(vm: ChatViewModel, channel: String, draft: ComposerDraft, state: ChatUiState) {
    var picker by remember { mutableStateOf<Picker?>(null) }
    val resolver = LocalContext.current.contentResolver
    val upload = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) vm.upload(resolver, uri)
    }
    CheersIconButton(onClick = { picker = Picker.Options }) { Icon(Icons.Filled.Add, "Message options") }
    CheersIconButton(onClick = { picker = Picker.Mention; vm.refreshMembers() }) {
        Icon(Icons.Filled.AlternateEmail, "Mention")
    }
    val panel = picker ?: return
    AlertDialog(
        onDismissRequest = { picker = null },
        title = { Text(when (panel) {
            Picker.Options -> "Message options"
            Picker.Context -> "Add to Context"
            Picker.Mention -> "Mention"
            Picker.Session -> "Session"
            Picker.Models -> "Model settings"
        }) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                if (panel == Picker.Options) {
                    CheersItemRow(title = "Upload", onClick = if (state.uploading) null else ({
                        picker = null
                        upload.launch(arrayOf("*/*"))
                    }))
                    CheersItemRow(title = "Artifacts", onClick = { picker = null; vm.artifacts.show() })
                    CheersItemRow(title = "Context", onClick = { picker = Picker.Context })
                    CheersItemRow(title = "Session", subtitle = draft.target?.label ?: "Auto",
                        onClick = { picker = Picker.Session; vm.loadChoices() })
                    CheersItemRow(title = "Model settings", onClick = { picker = Picker.Models; vm.loadSettings() })
                } else if (panel == Picker.Models) {
                    ModelControls(state, vm)
                } else if (panel == Picker.Mention) {
                    state.membersError?.let {
                        Text(it)
                        CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::refreshMembers)
                    }
                    val members = state.members.filter { it.memberType in setOf("user", "bot") }.map {
                        DraftMention(it.memberId, it.displayName ?: it.username ?: it.memberId)
                    }
                    (listOf(DraftMention("all", "all", group = true)) + members).forEach { member ->
                        CheersItemRow(title = "@${member.label}", onClick = {
                            vm.updateDraft(draft.mention(member))
                            picker = null
                        })
                    }
                } else if (panel == Picker.Context) {
                    contextOptions(channel).forEach { ref ->
                        val selected = draft.references.any { it.reference == ref }
                        CheersItemRow(title = ref.label!!, selected = selected, status = { if (selected) Text("✓") },
                            onClick = { vm.toggle(ref); picker = null })
                    }
                } else {
                    if (state.targetUnavailable) Text("Unavailable. Choose another session or Auto.")
                    CheersItemRow(title = "Auto", subtitle = "Route by @mention to each bot’s primary",
                        selected = draft.target == null, onClick = {
                            vm.updateDraft(draft.copy(target = null))
                            picker = null
                        })
                    if (!state.loadingChoices) state.members.filter { it.memberType == "bot" }.forEach { bot ->
                        val name = bot.displayName ?: bot.username ?: bot.memberId
                        CheersItemRow(title = "New session · $name", onClick = { vm.createSession(bot) })
                    }
                    when {
                        state.loadingChoices -> CircularProgressIndicator()
                        state.choicesError != null -> {
                            Text(state.choicesError)
                            CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::loadChoices)
                        }
                        state.choices.isEmpty() -> Text("No sessions")
                        else -> state.choices.forEach { choice ->
                            val selected = draft.target?.sessionId == choice.target.sessionId
                            CheersItemRow(title = choice.target.label, selected = selected,
                                subtitle = listOfNotNull(choice.status, if (choice.primary) "Primary" else null).joinToString(" · "),
                                criticalStatus = { if (selected) Text("✓") },
                                trailing = { if (choice.status != "closed") SessionActions(vm, choice) },
                                onClick = if (choice.status == "closed") null else ({
                                    vm.updateDraft(draft.copy(target = choice.target))
                                    picker = null
                                }))
                        }
                    }
                }
            }
        },
        confirmButton = { CheersContentActionButton(CheersContentAction.Dismiss) { picker = null } },
    )
}

@Composable
fun MessageActions(vm: ChatViewModel, channel: String, message: MessageDto, dismiss: () -> Unit) {
    AlertDialog(onDismissRequest = dismiss, title = { Text(message.senderName ?: "Message") },
        text = {
            Column {
                CheersItemRow(title = "Reply", onClick = {
                    vm.state.value.draft?.let {
                        vm.updateDraft(it.copy(reply = DraftReply(message.msgId, message.senderName ?: "message")))
                    }
                    dismiss()
                })
                contextOptions(channel, message).forEach { ref ->
                    val selected = vm.state.value.draft?.references.orEmpty().any { it.reference == ref }
                    CheersItemRow(title = if (selected) "Remove from Context" else "Add to Context", onClick = {
                        vm.toggle(ref)
                        dismiss()
                    })
                }
            }
        }, confirmButton = { CheersContentActionButton(CheersContentAction.Cancel, onClick = dismiss) })
}

@Composable
private fun SessionActions(vm: ChatViewModel, choice: SessionChoice) {
    var menu by remember { mutableStateOf(false) }
    var closing by remember { mutableStateOf(false) }
    androidx.compose.foundation.layout.Box {
        CheersIconButton(onClick = { menu = true }) {
            Icon(Icons.Filled.MoreVert, "Manage ${choice.target.label}")
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            if (!choice.primary) DropdownMenuItem(text = { Text("Make primary") },
                onClick = { menu = false; vm.makePrimary(choice) })
            DropdownMenuItem(text = { Text("Close session") }, onClick = { menu = false; closing = true })
        }
    }
    if (closing) AlertDialog(onDismissRequest = { closing = false },
        title = { Text("Close this session?") },
        text = { Text("${choice.target.label}\nThis ends all bindings for the Session.") },
        confirmButton = { CheersTextAction("Close session", onClick = { closing = false; vm.closeSession(choice) }) },
        dismissButton = { CheersTextAction("Cancel", onClick = { closing = false }) })
}

@Composable
private fun ModelControls(state: ChatUiState, vm: ChatViewModel) {
    if (state.loadingChoices) CircularProgressIndicator()
    else if (state.choicesError != null) {
        Text(state.choicesError)
        CheersNavigationButton(CheersNavigationAction.Refresh, onClick = vm::loadSettings)
    } else if (state.controls.isEmpty()) Text("No primary sessions")
    else state.choices.filter { it.primary }.forEach { choice ->
        val controls = state.controls[choice.target.botId] ?: return@forEach
        SectionHeader(choice.target.label)
        if (controls.canMode == true) {
            controls.modes.orEmpty().forEach { mode ->
                CheersItemRow(title = mode, selected = mode == (choice.permissionMode ?: controls.mode),
                    onClick = { vm.configure(choice, null, mode) })
            }
        }
        if (controls.canConfigure == true) {
            controls.options.orEmpty().forEach { setting ->
                Text(setting.name ?: setting.id)
                setting.options.orEmpty().forEach { option ->
                    CheersItemRow(title = option.name ?: option.value, selected = option.value == setting.current,
                        onClick = { vm.configure(choice, setting.id, option.value) })
                }
            }
        }
        if (controls.canMode != true && controls.canConfigure != true) Text("No configurable options")
    }
}
