package com.cheers.android.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.cheers.android.data.api.*
import com.cheers.android.ui.components.*
import kotlinx.serialization.json.*

@Composable
fun MainTabs(active: Destination, pending: Int, select: (Destination) -> Unit) {
    NavigationBar {
        Destination.entries.forEach { page ->
            val icon = when (page) {
                Destination.Chats -> Icons.Filled.ChatBubble
                Destination.Activity -> Icons.Filled.Notifications
                Destination.Fleet -> Icons.Filled.Devices
                Destination.Friends -> Icons.Filled.People
                Destination.Settings -> Icons.Filled.Settings
            }
            NavigationBarItem(selected = active == page, onClick = { select(page) },
                icon = {
                    BadgedBox(badge = {
                        if (page == Destination.Activity && pending > 0) Badge { Text(pending.toString()) }
                    }) { Icon(icon, null) }
                }, label = { Text(page.title) })
        }
    }
}

@Composable
private fun Decision(label: String, description: String, enabled: Boolean, confirm: () -> Unit) {
    var reviewing by remember(description) { mutableStateOf(false) }
    TextButton(onClick = { reviewing = true }, enabled = enabled) { Text(label) }
    if (reviewing) AlertDialog(onDismissRequest = { reviewing = false },
        title = { Text("$label?") },
        text = { Text(description, Modifier.verticalScroll(rememberScrollState())) },
        confirmButton = { TextButton(enabled = enabled, onClick = { reviewing = false; confirm() }) { Text(label) } },
        dismissButton = { TextButton(onClick = { reviewing = false }) { Text("Cancel") } })
}

private val reviewJson = Json { prettyPrint = true }

@Composable
fun ApprovalRow(message: MessageDto, vm: MobileViewModel, state: MobileState) {
    val data = message.contentData ?: return
    val title = (data["title"] as? JsonPrimitive)?.contentOrNull ?: "Approval request"
    val result = state.decisions[message.msgId]
    var review by remember(message) { mutableStateOf(false) }
    val summary = when {
        result != null -> result.decision + " · " + (result.deliveryState?.replace('_', ' ')
            ?: if (result.delivered) "Delivered" else "Delivery unconfirmed")
        (data["resolved"] as? JsonPrimitive)?.booleanOrNull == true -> listOfNotNull("Resolved",
            (data["delivery_state"] as? JsonPrimitive)?.contentOrNull?.replace('_', ' ')).joinToString(" · ")
        message.requestId() == null || message.approvalOptions().isEmpty() -> "Unavailable"
        else -> "Review"
    }
    CheersItemRow(title = title, subtitle = listOfNotNull(message.senderName, summary).joinToString(" · "),
        onClick = if (summary == "Review") ({ review = true }) else null)
    if (review && result == null) {
        val details = listOfNotNull(message.senderName, (data["body"] as? JsonPrimitive)?.contentOrNull,
            data["tool"]?.let { reviewJson.encodeToString(JsonElement.serializer(), it) })
            .joinToString("\n")
        AlertDialog(onDismissRequest = { if (!state.busy) review = false },
            title = { Text(title) }, text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Text(details)
                    state.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    message.approvalOptions().forEach { (id, label) ->
                        Decision(label, "$title\n$details\n$id", !state.busy) { vm.decide(message, id) }
                    }
                }
            }, confirmButton = { TextButton(onClick = { review = false }) { Text("Close") } })
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DirectoryPage(page: Destination, vm: MobileViewModel, state: MobileState) {
    var query by rememberSaveable { mutableStateOf("") }
    val available = !state.busy && !state.loading
    fun matches(text: String) = text.contains(query.trim(), ignoreCase = true)
    Scaffold(topBar = {
        TopAppBar(title = { Text(page.title) }, actions = {
            CheersNavigationButton(CheersNavigationAction.Refresh, enabled = available) { vm.refresh(page) }
        })
    }) { padding ->
        LazyColumn(Modifier.fillMaxSize().padding(padding), contentPadding = PaddingValues(horizontal = 16.dp)) {
            item {
                if (state.loading || state.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
                state.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                OutlinedTextField(query, { query = it }, singleLine = true,
                    modifier = Modifier.fillMaxWidth(), placeholder = { Text("Search ${page.title}") })
            }
            when (page) {
                Destination.Activity -> {
                    val invites = state.invites.filter { matches(it.title) }
                    val approvals = state.approvals.filter { matches(it.contentData.toString()) }
                    if (invites.isEmpty() && approvals.isEmpty() && available) item { Text("No activity") }
                    items(approvals, key = { it.msgId }) { ApprovalRow(it, vm, state) }
                    items(invites, key = { it.id }) { invite ->
                        val detail = listOfNotNull(invite.actor, invite.role, invite.botName, invite.cwd)
                            .plus(invite.dirs.orEmpty()).joinToString("\n")
                        CheersItemRow(title = invite.title, subtitle = detail)
                        if (invite.kind in setOf("friend_request", "workspace_invite", "channel_invite", "bot_channel_invite")) {
                            Row {
                                Decision("Decline", invite.title, available) { vm.respond(invite, false) }
                                Decision("Accept", invite.title + "\n" + detail, available) { vm.respond(invite, true) }
                            }
                        }
                    }
                }
                Destination.Fleet -> {
                    item { SectionHeader("Bots") }
                    val bots = state.bots.filter { matches(it.displayName.orEmpty() + it.username.orEmpty()) }
                    if (bots.isEmpty() && available) item { Text("No bots") }
                    items(bots, key = { it.id }) { bot ->
                        CheersItemRow(title = bot.displayName ?: bot.username ?: bot.id, subtitle = bot.username,
                            onClick = if (available && bot.disabled != true) ({ vm.message(bot.id, true) }) else null,
                            status = { Text(if (bot.disabled == true) "Disabled" else "Message") })
                    }
                    item { SectionHeader("Hosts") }
                    val hosts = state.hosts.filter { matches(it.device + it.botName + it.agent) }
                    if (hosts.isEmpty() && available) item { Text("No hosts") }
                    items(hosts) { host ->
                        CheersItemRow(title = host.device, subtitle = "${host.botName} · ${host.agent}",
                            status = { Text(if (host.online) "Online" else host.status) })
                    }
                }
                Destination.Friends -> {
                    item {
                        TextButton(enabled = query.isNotBlank() && available, onClick = { vm.find(query) }) { Text("Find people") }
                    }
                    items(state.results.filter { matches(it.username) || matches(it.displayName.orEmpty()) }) { user ->
                        CheersItemRow(title = user.displayName ?: user.username, subtitle = "@${user.username}", trailing = {
                            Decision("Add", user.username, available) {
                                vm.perform(page) { addFriend(mapOf("friend_id" to user.id)) }
                            }
                        })
                    }
                    for ((heading, requests) in listOf("Incoming" to state.incoming, "Outgoing" to state.outgoing)) {
                        if (requests.isNotEmpty()) item { SectionHeader(heading) }
                        items(requests.filter { matches(it.username + it.displayName.orEmpty()) }) { user ->
                            CheersItemRow(title = user.displayName ?: user.username, subtitle = user.username)
                            Row {
                                if (heading == "Incoming") Decision("Accept", user.username, available) {
                                    vm.perform(page) { acceptFriend(user.id) }
                                }
                                user.friendshipId?.let { id ->
                                    Decision(if (heading == "Incoming") "Decline" else "Withdraw", user.username, available) {
                                        vm.perform(page) { cancelRequest(id) }
                                    }
                                }
                            }
                        }
                    }
                    item { SectionHeader("Friends") }
                    val friends = state.friends.filter { matches(it.username + it.displayName.orEmpty()) }
                    if (available && friends.isEmpty()) item { Text("No friends found") }
                    items(friends, key = { it.id }) { friend ->
                        CheersItemRow(title = friend.displayName ?: friend.username, subtitle = "@${friend.username}",
                            status = { Text("Message") }, onClick = if (available) ({ vm.message(friend.id, false) }) else null)
                        Row {
                            Decision("Remove", friend.username, available) { vm.perform(page) { removeFriend(friend.id) } }
                            Decision("Block", friend.username, available) {
                                vm.perform(page) { changeBlock("block", mapOf("user_id" to friend.id)) }
                            }
                        }
                    }
                    if (state.blocked.isNotEmpty()) item { SectionHeader("Blocked") }
                    items(state.blocked.filter { matches(it.username) }) { user ->
                        CheersItemRow(title = user.username, trailing = {
                            Decision("Unblock", user.username, available) {
                                vm.perform(page) { changeBlock("unblock", mapOf("user_id" to user.id)) }
                            }
                        })
                    }
                }
                else -> Unit
            }
        }
    }
}

@Composable
fun Devices(vm: MobileViewModel, state: MobileState) {
    SectionHeader("Devices and sessions")
    state.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    if (state.loading) LinearProgressIndicator()
    state.devices.forEach { device ->
        key(device.id) {
            CheersItemRow(title = device.device ?: device.client, subtitle = device.lastSeen, trailing = {
                if (device.current) Text("This device")
                else Decision("Revoke", device.device ?: device.client, !state.busy) {
                    vm.perform(Destination.Settings) { revokeDevice(device.id) }
                }
            })
        }
    }
}
