package com.cheers.android.data.api

import retrofit2.http.Body
import retrofit2.http.DELETE
import kotlinx.serialization.json.JsonElement
import retrofit2.http.GET
import retrofit2.http.Header
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Url
import retrofit2.http.Query

/**
 * REST surface of the Cheers gateway used by the mobile v1 flow.
 *
 * Paths are RELATIVE (no leading slash) so they resolve against a base URL
 * that already carries the /api/v1/ prefix, e.g. "http://10.0.2.2:30080/api/v1/".
 */
interface CheersApi {
    @retrofit2.http.Streaming
    @GET("files/{fileId}/download")
    suspend fun downloadFile(@Path("fileId") fileId: String): okhttp3.ResponseBody

    // ── Auth ──
    @POST("auth/login")
    suspend fun login(@Body body: LoginRequest): LoginResponse

    @POST("auth/refresh")
    suspend fun refresh(@Body body: RefreshRequest): LoginResponse

    @POST("auth/logout-current")
    suspend fun logout(@Header("Authorization") authorization: String): OkResponse

    // ── Workspaces ──
    @GET("workspaces")
    suspend fun listWorkspaces(): List<WorkspaceDto>

    @GET("workspaces/personal")
    suspend fun personalWorkspace(): WorkspaceDto

    // ── Channels ──
    @POST("workspaces")
    suspend fun createWorkspace(@Body body: Map<String, String>): WorkspaceDto

    @POST("channels")
    suspend fun createChannel(@Body body: NewChannel): ChannelDto

    @GET("auth/sessions")
    suspend fun devices(): List<DeviceSession>

    @DELETE("auth/sessions/{id}")
    suspend fun revokeDevice(@Path("id") id: String)

    @GET("fleet/hosts")
    suspend fun hosts(): FleetHosts

    @GET("notifications")
    suspend fun invitations(): List<Invitation>

    @POST("workspaces/{id}/{action}")
    suspend fun workspaceInvite(@Path("id") id: String, @Path("action") action: String)

    @POST("channels/{id}/{action}")
    suspend fun channelInvite(@Path("id") id: String, @Path("action") action: String)

    @POST("channels/{id}/bot-invites/{bot}/{action}")
    suspend fun botInvite(@Path("id") id: String, @Path("bot") bot: String, @Path("action") action: String)

    @POST("channels/{channel}/permissions/{id}/resolve")
    suspend fun resolve(@Path("channel") channel: String, @Path("id") id: String,
                        @Body option: Map<String, String>): ApprovalResult

    @GET("friends/requests")
    suspend fun requests(@Query("direction") direction: String): List<UserSummary>

    @GET("friends/search")
    suspend fun searchUsers(@Query("q") query: String): List<UserSummary>

    @POST("friends")
    suspend fun addFriend(@Body body: Map<String, String>): JsonElement

    @DELETE("friends")
    suspend fun removeFriend(@Query("friend_id") id: String)

    @DELETE("friends/requests/{id}")
    suspend fun cancelRequest(@Path("id") id: String)

    @POST("friends/requests/{user}/accept")
    suspend fun acceptFriend(@Path("user") user: String, @Body body: Map<String, String> = emptyMap()): JsonElement

    @GET("friends/blocks")
    suspend fun blocked(): List<UserSummary>

    @POST("friends/{action}")
    suspend fun changeBlock(@Path("action") action: String, @Body body: Map<String, String>): JsonElement

    @GET("friends")
    suspend fun friends(): List<Friend>

    @GET("bots")
    suspend fun bots(): List<Bot>

    @POST("channels/dm")
    suspend fun directMessage(@Body target: Map<String, String>): ChannelDto

    @GET("channels/notification-preferences")
    suspend fun mutedChannels(): MutedChannels

    @retrofit2.http.PUT("channels/{channelId}/notification-preference")
    suspend fun setMuted(@Path("channelId") id: String, @Body body: Map<String, Boolean>): kotlinx.serialization.json.JsonElement

    @POST("channels/{channelId}/leave")
    suspend fun leave(@Path("channelId") id: String): kotlinx.serialization.json.JsonElement

    @GET("channels")
    suspend fun listChannels(@Query("workspace_id") workspaceId: String): List<ChannelDto>

    @GET("channels/dm")
    suspend fun listDms(): List<ChannelDto>

    @GET("channels/{channelId}")
    suspend fun getChannel(@Path("channelId") channelId: String): ChannelDto

    @GET("channels/{channelId}/members")
    suspend fun listMembers(@Path("channelId") channelId: String): List<ChannelMemberDto>

    @POST("channels/{channelId}/read")
    suspend fun markRead(@Path("channelId") channelId: String): OkResponse

    @GET("channels/{channelId}/bots/{botId}/sessions")
    suspend fun sessions(@Path("channelId") channel: String, @Path("botId") bot: String): SessionList

    @POST("channels/{channel}/bots/{bot}/sessions")
    suspend fun newSession(@Path("channel") channel: String, @Path("bot") bot: String,
                           @Body body: Map<String, String> = emptyMap()): AgentSession

    @DELETE("channels/{channel}/bots/{bot}/sessions/{id}")
    suspend fun closeSession(@Path("channel") channel: String, @Path("bot") bot: String, @Path("id") id: String)

    @POST("channels/{channel}/bots/{bot}/sessions/{id}/primary")
    suspend fun makePrimary(@Path("channel") channel: String, @Path("bot") bot: String, @Path("id") id: String,
                            @Body body: Map<String, String> = emptyMap()): OkResponse

    @GET("channels/{channel}/bots/{bot}/session-controls")
    suspend fun controls(@Path("channel") channel: String, @Path("bot") bot: String): SessionControls

    @POST("channels/{channel}/bots/{bot}/sessions/{id}/{action}")
    suspend fun configure(@Path("channel") channel: String, @Path("bot") bot: String, @Path("id") id: String,
                          @Path("action") action: String, @Body body: Map<String, String>): OkResponse

    @POST("files")
    suspend fun uploadFile(
        @Query("channel_id") channel: String, @Query("filename") name: String,
        @Query("content_type") type: String, @Body body: okhttp3.RequestBody,
    ): MessageFileRef

    // ── Messages ──
    @POST("channels/latest-messages")
    suspend fun latestMessages(@Body request: LatestMessagesRequest): MessagesPage

    @GET("channels/{channelId}/messages")
    suspend fun listMessages(
        @Path("channelId") channelId: String,
        @Query("before") before: String? = null,
        @Query("since_seq") sinceSeq: Long? = null,
        @Query("query") query: String? = null,
        @Query("limit") limit: Int? = null,
    ): MessagesPage

    @GET("channels/{channelId}/messages/{messageId}")
    suspend fun getMessage(@Path("channelId") channelId: String, @Path("messageId") messageId: String): MessageDto

    // Explicit, same-origin v2 URLs preserve deployment mount prefixes without
    // putting parent traversal in Retrofit's @Path template.
    @POST
    suspend fun submitMessage(@Url url: okhttp3.HttpUrl, @Body body: okhttp3.RequestBody): retrofit2.Response<okhttp3.ResponseBody>

    @GET
    suspend fun submissionReceipt(@Url url: okhttp3.HttpUrl): retrofit2.Response<okhttp3.ResponseBody>

    @GET("channels/{channelId}/ai-disclosures")
    suspend fun aiDisclosures(@Path("channelId") channelId: String): List<kotlinx.serialization.json.JsonObject>

    @POST("channels/{channelId}/bots/{botId}/ai-consent")
    suspend fun grantAiConsent(@Path("channelId") channelId: String, @Path("botId") botId: String, @Body body: ConsentGrant): ConsentResult
}
