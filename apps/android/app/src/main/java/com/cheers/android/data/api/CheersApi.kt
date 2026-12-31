package com.cheers.android.data.api

import retrofit2.http.Body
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
    @GET("channels")
    suspend fun listChannels(@Query("workspace_id") workspaceId: String): List<ChannelDto>

    @GET("channels/dm")
    suspend fun listDms(): List<ChannelDto>

    @GET("channels/{channelId}")
    suspend fun getChannel(@Path("channelId") channelId: String): ChannelDto

    @GET("channels/{channelId}/bots/{botId}/sessions")
    suspend fun listSessions(
        @Path("channelId") channelId: String,
        @Path("botId") botId: String,
    ): ChannelSessionsDto

    @GET("channels/{channelId}/members")
    suspend fun listMembers(@Path("channelId") channelId: String): List<ChannelMemberDto>

    @POST("channels/{channelId}/read")
    suspend fun markRead(@Path("channelId") channelId: String): OkResponse

    // ── Messages ──
    @GET("channels/{channelId}/messages")
    suspend fun listMessages(
        @Path("channelId") channelId: String,
        @Query("before") before: String? = null,
        @Query("since_seq") sinceSeq: Long? = null,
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
