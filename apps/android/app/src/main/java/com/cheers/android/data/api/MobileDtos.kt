package com.cheers.android.data.api

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class FleetHosts(val hosts: List<FleetHost>)

@Serializable
data class FleetHost(
    @SerialName("host_id") val id: String,
    @SerialName("bot_name") val botName: String,
    @SerialName("device_name") val device: String,
    @SerialName("agent_type") val agent: String,
    val online: Boolean,
    val status: String,
)

@Serializable
data class UserSummary(
    @SerialName("user_id") val id: String,
    val username: String,
    @SerialName("display_name") val displayName: String? = null,
    @SerialName("friendship_id") val friendshipId: String? = null,
)

@Serializable
data class Invitation(
    val id: String, val kind: String, val title: String, val role: String? = null,
    @SerialName("actor_name") val actor: String? = null,
    @SerialName("friendship_id") val friendship: String? = null,
    @SerialName("requester_user_id") val requester: String? = null,
    @SerialName("workspace_id") val workspace: String? = null,
    @SerialName("channel_id") val channel: String? = null,
    @SerialName("bot_id") val bot: String? = null,
    @SerialName("bot_name") val botName: String? = null,
    @SerialName("requested_cwd") val cwd: String? = null,
    @SerialName("requested_additional_dirs") val dirs: List<String>? = null,
)

@Serializable
data class DeviceSession(
    @SerialName("session_id") val id: String,
    val client: String, val current: Boolean,
    @SerialName("device_name") val device: String? = null,
    @SerialName("last_seen_at") val lastSeen: String,
)

@Serializable
data class ApprovalResult(
    val ok: Boolean, val delivered: Boolean, val decision: String,
    @SerialName("delivery_state") val deliveryState: String? = null,
)

@Serializable
data class LatestMessagesRequest(@SerialName("channel_ids") val ids: List<String>)

@Serializable
data class ConsentResult(val consented: Boolean, @SerialName("policy_version") val version: String? = null)

@Serializable
data class Disclosure(
    @SerialName("bot_id") val id: String,
    @SerialName("bot_name") val name: String,
    @SerialName("policy_version") val version: String,
    @SerialName("provider_name") val provider: String? = null,
    @SerialName("privacy_url") val privacy: String? = null,
    @SerialName("data_use") val use: String? = null,
)

@Serializable
data class SessionControls(
    @SerialName("can_set_mode") val canMode: Boolean? = null,
    @SerialName("can_set_config_option") val canConfigure: Boolean? = null,
    @SerialName("allowed_modes") val modes: List<String>? = null,
    @SerialName("current_mode") val mode: String? = null,
    @SerialName("config_options") val options: List<ConfigOption>? = null,
)

@Serializable
data class ConfigOption(
    val id: String, val name: String? = null,
    @SerialName("current_value") val current: String? = null,
    val options: List<ConfigChoice>? = null,
)

@Serializable
data class ConfigChoice(val value: String, val name: String? = null)
