use crate::domain::bot_execution::authorization::{Permissions, TurnPolicy, TurnProfile};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use tokio::sync::oneshot;
use tracing::info;
use uuid::Uuid;

use crate::{
    api::middleware::Claims,
    app_state::AppState,
    domain::messages::{self, CreateMessageParams},
    errors::AppError,
};

struct PendingSuggestion {
    bot_id: Uuid,
    response: oneshot::Sender<Result<String, String>>,
}

static PENDING_SUGGESTIONS: LazyLock<Mutex<HashMap<Uuid, PendingSuggestion>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Locks [`PENDING_SUGGESTIONS`], recovering the guard if another thread panicked
/// while holding it.
///
/// This map is a request registry, not a cache: a plain `.unwrap()` turned an
/// unrelated panic into a poisoned-lock panic on whichever worker next handled a
/// suggestion request, and *skipping* the operation on poison would be worse —
/// the requester would wait out the full 90s timeout with nothing left that can
/// complete it. A panic cannot leave a `HashMap` structurally invalid, so
/// recovering the guard preserves the original behaviour exactly.
fn pending_suggestions() -> std::sync::MutexGuard<'static, HashMap<Uuid, PendingSuggestion>> {
    PENDING_SUGGESTIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/** Claim a private result before task-claim evaluation handles its legacy envelope. */
pub fn complete_suggestion_request(
    bot_id: Uuid,
    request_id: Uuid,
    content: Option<&str>,
    error: Option<&str>,
) -> bool {
    let Ok(mut pending) = PENDING_SUGGESTIONS.lock() else {
        return false;
    };
    if pending
        .get(&request_id)
        .is_none_or(|request| request.bot_id != bot_id)
    {
        return false;
    }
    if let Some(request) = pending.remove(&request_id) {
        let result = error.map(|e| Err(e.to_string())).unwrap_or_else(|| {
            content
                .map(str::to_string)
                .ok_or_else(|| "Bot returned no suggestions".to_string())
        });
        let _ = request.response.send(result);
    }
    true
}

pub async fn request_suggestions(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, msg_id)): Path<(Uuid, Uuid)>,
) -> Result<impl IntoResponse, AppError> {
    let user_id: Uuid = claims
        .sub
        .parse()
        .map_err(|_| AppError::Unauthorized("invalid user_id".into()))?;
    let member: Option<String> = sqlx::query_scalar!(
        "SELECT member_id FROM channel_memberships WHERE channel_id=$1 AND member_id=$2 AND member_type='user'",
        channel_id.to_string(),
        user_id.to_string(),
    ).fetch_optional(&state.db).await
        .map_err(|e| AppError::Internal(e.to_string()))?;
    if member.is_none() {
        return Err(AppError::Forbidden("not a channel member".into()));
    }
    let source = sqlx::query!(
        "SELECT m.sender_id, m.content,
                EXISTS(SELECT 1 AS present FROM channel_memberships cm
                       WHERE cm.channel_id=m.channel_id AND cm.member_id=m.sender_id AND cm.member_type='bot') AS bot_is_member,
                COALESCE((b.binding_config->'connector_control'->'capabilities'->>'suggested_questions')::boolean, FALSE) AS suggestions_supported
         FROM messages m LEFT JOIN bots b ON b.bot_id=m.sender_id
         WHERE m.msg_id=$1 AND m.channel_id=$2 AND m.sender_type='bot' AND m.is_partial=FALSE AND m.is_deleted=FALSE AND m.is_secret=FALSE",
        msg_id.to_string(),
        channel_id.to_string(),
    ).fetch_optional(&state.db).await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .ok_or(AppError::NotFound)?;
    let bot_id: Uuid = Some(source.sender_id.clone())
        .and_then(|s| s.parse().ok())
        .ok_or(AppError::NotFound)?;
    if !source.bot_is_member.unwrap_or(false) {
        return Err(AppError::Forbidden(
            "That bot is no longer in this channel".into(),
        ));
    }
    if !source.suggestions_supported.unwrap_or(false) {
        return Err(AppError::BadRequest(
            "This bot needs a newer connector to suggest questions".into(),
        ));
    }
    if !state.bot_locator.is_online(bot_id).await {
        return Err(AppError::BadRequest("That bot is offline".into()));
    }
    let source_text = source.content.clone();
    let request_id = Uuid::new_v4();
    let (send, receive) = oneshot::channel();
    pending_suggestions().insert(
        request_id,
        PendingSuggestion {
            bot_id,
            response: send,
        },
    );
    let frame = serde_json::json!({
        "type":"suggestion_request", "v":1, "request_id":request_id,
        "channel_id":channel_id,
        "provider_session_key":format!("cheers:suggestions:{channel_id}:{bot_id}:{request_id}"),
        "source_text":source_text.chars().take(4000).collect::<String>(),
    });
    if !state.bot_locator.dispatch_task(bot_id, frame).await {
        pending_suggestions().remove(&request_id);
        return Err(AppError::BadRequest(
            "That bot could not receive the request".into(),
        ));
    }
    let result = tokio::time::timeout(std::time::Duration::from_secs(90), receive).await;
    pending_suggestions().remove(&request_id);
    let content = result
        .map_err(|_| AppError::BadRequest("Suggestion request timed out".into()))?
        .map_err(|_| AppError::BadRequest("Suggestion request ended unexpectedly".into()))?
        .map_err(AppError::BadRequest)?;
    if content.len() > 8192 {
        return Err(AppError::BadRequest(
            "Bot returned too much suggestion text".into(),
        ));
    }
    let cleaned = content
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let raw: serde_json::Value = serde_json::from_str(cleaned)
        .map_err(|_| AppError::BadRequest("Bot returned invalid suggestions".into()))?;
    let suggestions =
        crate::domain::suggestions::validate(&raw).map_err(|e| AppError::BadRequest(e.into()))?;
    Ok(Json(serde_json::json!({ "suggestions": suggestions })))
}

#[cfg(test)]
mod suggestion_tests {
    use super::*;

    #[tokio::test]
    async fn only_the_requested_bot_can_complete_a_private_result() {
        let owner = Uuid::new_v4();
        let request_id = Uuid::new_v4();
        let (send, receive) = oneshot::channel();
        pending_suggestions().insert(
            request_id,
            PendingSuggestion {
                bot_id: owner,
                response: send,
            },
        );
        assert!(!complete_suggestion_request(
            Uuid::new_v4(),
            request_id,
            Some("[]"),
            None
        ));
        assert!(complete_suggestion_request(
            owner,
            request_id,
            Some("[]"),
            None
        ));
        assert_eq!(receive.await.unwrap().unwrap(), "[]");
    }
}

// ── POST /api/v1/channels/{channel_id}/messages ────────────────────────────

#[derive(Deserialize)]
pub struct SendMessageRequest {
    #[serde(default)]
    pub(crate) turn_profile: TurnProfile,
    pub(crate) turn_permissions: Option<Permissions>,
    pub content: Option<String>,
    pub msg_type: Option<String>,
    pub reply_to_msg_id: Option<Uuid>,
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub mention_ids: Vec<Uuid>,
    /// @mentions by name or group token (`@all`/`@bots`/`@humans`/`@here`),
    /// resolved server-side. Lets a human group-mention the room, mirroring the
    /// bot `post_message` path.
    #[serde(default)]
    pub mention_names: Vec<String>,
    /// Optional: route the prompt to a specific "other" session in this channel
    /// (else the channel's primary session).
    #[serde(default)]
    pub session_id: Option<Uuid>,
    /// Optional resource-context bundle (docs/design/RESOURCE_CONTEXT.md): refs to
    /// Cheers resources (plan / file / message / activity) the sender attached to
    /// this message. Persisted and threaded into any triggered bot's task frame.
    #[serde(default)]
    pub context_bundle: Option<serde_json::Value>,
    #[serde(default)]
    pub content_data: Option<serde_json::Value>,
}

#[cfg(test)]
mod protojson_contract_tests {
    use super::*;
    use cheers_contracts::{chat::v1::SendMessageRequest as ProtoRequest, protojson};

    #[test]
    fn generated_requests_preserve_legacy_admission_fields() {
        let fixtures: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../packages/cheers-contracts/fixtures/protojson.json"
        ))
        .unwrap();
        for case in fixtures.iter().filter(|case| case["type"] == "send") {
            let original = serde_json::from_value::<SendMessageRequest>(case["input"].clone());
            assert_eq!(
                original.is_ok(),
                case["legacy_accept"].as_bool().unwrap(),
                "{}",
                case["id"]
            );
            if case["reject"].as_bool() == Some(true) || original.is_err() {
                continue;
            }
            let generated: ProtoRequest = protojson::from_value(case["input"].clone()).unwrap();
            let migrated: SendMessageRequest =
                serde_json::from_value(protojson::to_value(&generated).unwrap()).unwrap();
            let original = original.unwrap();
            assert_eq!(original.content, migrated.content, "{}", case["id"]);
            assert_eq!(original.reply_to_msg_id, migrated.reply_to_msg_id);
            assert_eq!(original.session_id, migrated.session_id);
            assert_eq!(original.file_ids, migrated.file_ids);
            assert_eq!(original.mention_ids, migrated.mention_ids);
            assert_eq!(original.mention_names, migrated.mention_names);
            assert_eq!(original.context_bundle, migrated.context_bundle);
            assert_eq!(original.content_data, migrated.content_data);
            assert_eq!(original.turn_profile, migrated.turn_profile);
            assert_eq!(original.turn_permissions, migrated.turn_permissions);
        }
    }

    #[test]
    fn generated_policy_preserves_domain_validation() {
        for (profile, policy, accepts) in [
            (
                "custom",
                Some(serde_json::json!({"files.read":"allow"})),
                true,
            ),
            ("custom", None, false),
            ("default", Some(serde_json::json!({})), false),
        ] {
            let mut input = serde_json::json!({"content":"test", "turn_profile":profile});
            if let Some(policy) = policy {
                input["turn_permissions"] = policy;
            }
            let proto: ProtoRequest = protojson::from_value(input).unwrap();
            let body: SendMessageRequest =
                serde_json::from_value(protojson::to_value(&proto).unwrap()).unwrap();
            assert_eq!(
                TurnPolicy::new(body.turn_profile, body.turn_permissions).is_ok(),
                accepts
            );
        }
    }
}

#[derive(Deserialize)]
struct ForwardRequest {
    source_channel_id: Uuid,
    source_workspace_id: Option<Uuid>,
    items: Vec<ForwardItem>,
}

#[derive(Deserialize)]
struct ForwardItem {
    msg_id: Uuid,
}

/// Only IDs cross the trust boundary. Resolve all requested messages under
/// the same membership snapshot, in caller order, without copying private
/// metadata, attachment references or interactive payloads.
pub async fn resolve_forward(
    db: &sqlx::PgPool,
    user_id: Uuid,
    data: &serde_json::Value,
) -> Result<(String, serde_json::Value), AppError> {
    let request = ForwardRequest::deserialize(&data["forward"])
        .map_err(|_| AppError::BadRequest("invalid content_data.forward".into()))?;
    let ids: Vec<_> = request
        .items
        .iter()
        .map(|item| item.msg_id.to_string())
        .collect();
    if ids.is_empty()
        || ids.len() > 100
        || ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len()
    {
        return Err(AppError::BadRequest(
            "forward 1 to 100 distinct messages".into(),
        ));
    }
    let source = request.source_channel_id.to_string();
    let rows = sqlx::query!(
        r#"SELECT c.workspace_id, c.name, c.type AS channel_type,
                  m.msg_id, m.sender_id, m.sender_type, m.created_at,
                  COALESCE(u.display_name, u.username, b.display_name, b.username, m.sender_id) AS "sender_name!",
                  COALESCE(u.avatar_url, b.avatar_url) AS avatar_url,
                  regexp_replace(m.content, '<#file:[^>]+>', '', 'g') AS "body!"
           FROM unnest($1::text[]) WITH ORDINALITY AS wanted(id, position)
           JOIN messages m ON m.msg_id = wanted.id AND m.channel_id = $2
           JOIN channels c ON c.channel_id = m.channel_id
           JOIN channel_memberships cm ON cm.channel_id = c.channel_id
                AND cm.member_id = $3 AND cm.member_type = 'user'
           LEFT JOIN users u ON m.sender_type = 'user' AND u.user_id = m.sender_id
           LEFT JOIN bots b ON m.sender_type = 'bot' AND b.bot_id = m.sender_id
           WHERE NOT m.is_deleted AND NOT m.is_partial AND NOT m.is_secret
           ORDER BY wanted.position"#,
        &ids, &source, user_id.to_string(),
    ).fetch_all(db).await?;
    // Give no indication which inaccessible message or channel exists.
    let first = rows.first().ok_or(AppError::NotFound)?;
    if rows.len() != ids.len()
        || request
            .source_workspace_id
            .is_some_and(|id| id.to_string() != first.workspace_id)
    {
        return Err(AppError::NotFound);
    }
    let dm = first.channel_type == "dm";
    let name = if dm {
        "Direct Message"
    } else {
        first.name.as_str()
    };
    let label = if dm {
        "a direct message".to_string()
    } else {
        format!("#{name}")
    };
    let mut text = format!("**↪ Forwarded from {label}**");
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let body = row.body.trim();
        if crate::domain::content_moderation::classify_text(body).is_some() {
            return Err(AppError::BadRequest(
                crate::domain::content_moderation::user_message().into(),
            ));
        }
        let quote = if body.is_empty() {
            "(empty message)"
        } else {
            body
        };
        if !items.is_empty() {
            text.push_str("\n>");
        }
        text.push_str(&format!(
            "\n> **{}**:\n> {}",
            row.sender_name,
            quote.replace('\n', "\n> ")
        ));
        items.push(serde_json::json!({
            "msg_id": row.msg_id, "sender_id": row.sender_id, "sender_name": row.sender_name,
            "sender_type": row.sender_type, "avatar_url": row.avatar_url,
            "content": body, "created_at": row.created_at,
        }));
    }
    Ok((
        text,
        serde_json::json!({"forward": {
            "source_workspace_id": first.workspace_id, "source_channel_id": source,
            "source_channel_name": name, "source_channel_type": first.channel_type, "items": items
        }}),
    ))
}

pub async fn send_message(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Json(body): Json<SendMessageRequest>,
) -> Result<impl IntoResponse, AppError> {
    info!(path = "POST /api/v1/channels/:channel_id/messages", channel_id = %channel_id, "handling send_message");

    let user_id: Uuid = claims
        .sub
        .parse()
        .map_err(|_| AppError::Unauthorized("invalid user_id".into()))?;

    info!(
        user_id = %user_id,
        msg_type = body.msg_type.as_deref().unwrap_or("text"),
        has_reply_to = body.reply_to_msg_id.is_some(),
        attachment_file_count = body.file_ids.len(),
        content_len = body.content.as_ref().map_or(0, String::len),
        "send_message request validated"
    );

    let mention_ids_for_push = body.mention_ids.clone();
    let (content, content_data) = if body.msg_type.as_deref() == Some("forward") {
        let data = body.content_data.as_ref().ok_or_else(|| {
            AppError::BadRequest("forward messages require content_data.forward".into())
        })?;
        let (text, snapshot) = resolve_forward(&state.db, user_id, data).await?;
        (text, Some(snapshot))
    } else {
        (
            body.content
                .ok_or_else(|| AppError::BadRequest("content is required".into()))?,
            None,
        )
    };
    let params = CreateMessageParams {
        user_id,
        channel_id,
        content,
        msg_type: body.msg_type,
        reply_to_msg_id: body.reply_to_msg_id,
        file_ids: body.file_ids,
        mention_ids: body.mention_ids,
        mention_names: body.mention_names,
        session_id: body.session_id,
        context_bundle: body.context_bundle,
        content_data,
        msg_id: None,
    };
    let policy = TurnPolicy::new(body.turn_profile, body.turn_permissions)?;
    let dto = messages::create_message_with_policy(
        &state.db,
        &state.fanout,
        &state.stream_registry,
        &state.bot_locator,
        params,
        policy,
    )
    .await?;

    // OS push: DM partners + @-mentioned users (design §5.3); regular channel
    // traffic never pushes. Spawned inside — the send path is untouched.
    crate::notify::push_message_fanout(&state, channel_id, user_id, mention_ids_for_push);

    info!(
        message_id = %dto.msg_id,
        channel_id = %channel_id,
        "send_message persisted and broadcasted"
    );

    // Out-of-app nudge to the @mentioned humans (kind=mention): Web Push for
    // browsers/PWA plus a user-scoped WS frame for the desktop shell. The
    // message is already durable + broadcast — both are fire-and-forget.
    let mention_targets: Vec<String> = dto
        .mentions
        .iter()
        .filter(|m| m.member_type == "user" && m.member_id != user_id.to_string())
        .map(|m| m.member_id.clone())
        .collect();
    let nudge = serde_json::json!({
        "kind": "mention",
        "channel_id": channel_id,
        "msg_id": dto.msg_id,
        "sender_name": dto.sender_name,
        "body": dto.content.chars().take(200).collect::<String>(),
    });
    crate::api::notifications::spawn_notify_users_ws(
        &state,
        mention_targets.clone(),
        nudge.clone(),
    );
    crate::infra::web_push::spawn_push_to_users(&state, mention_targets, nudge);

    Ok((StatusCode::CREATED, Json(dto)))
}

// ── GET /api/v1/channels/{channel_id}/messages ─────────────────────────────

#[derive(Deserialize)]
pub struct ListMessagesQuery {
    pub query: Option<String>,
    pub before: Option<String>,
    #[serde(rename = "before_id")]
    pub before_id: Option<String>,
    #[serde(rename = "around_id")]
    pub around_id: Option<String>,
    pub after: Option<String>,
    #[serde(rename = "after_id")]
    pub after_id: Option<String>,
    /// `channel_seq`-based catch-up cursor: return terminal messages with
    /// `channel_seq > since_seq` ascending (reconnect/refresh path).
    pub since_seq: Option<i64>,
    #[serde(default = "default_limit")]
    pub limit: i64,
}

#[derive(Serialize)]
pub struct CancelMessageResponse {
    pub msg_id: String,
    pub delivered: bool,
}

fn default_limit() -> i64 {
    50
}

pub async fn list_messages(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path(channel_id): Path<Uuid>,
    Query(q): Query<ListMessagesQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    info!(
        path = "GET /api/v1/channels/:channel_id/messages",
        channel_id = %channel_id,
        since_seq = ?q.since_seq,
        before = ?q.before.as_deref().or(q.before_id.as_deref()).or(q.around_id.as_deref()),
        limit = q.limit,
        "handling list_messages"
    );

    let user_id: Uuid = claims
        .sub
        .parse()
        .map_err(|_| AppError::Unauthorized("invalid user_id".into()))?;

    let limit = q.limit.clamp(1, 200);
    let search_query = q
        .query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let page = if let Some(search_query) = search_query {
        messages::search_messages(
            &state.db,
            user_id,
            channel_id,
            search_query,
            q.before,
            limit,
        )
        .await?
    } else if let Some(since_seq) = q.since_seq {
        messages::list_messages_since_seq(&state.db, user_id, channel_id, since_seq, limit).await?
    } else {
        let before = q.before.or(q.before_id).or(q.around_id);
        let after = q.after.or(q.after_id);
        messages::list_messages(&state.db, user_id, channel_id, before, after, limit).await?
    };
    let messages = page.messages;
    let has_more = page.has_more;
    info!(
        user_id = %user_id,
        channel_id = %channel_id,
        return_count = messages.len(),
        "list_messages returned"
    );

    Ok(Json(serde_json::json!({
        "messages": &messages,
        "data": &messages,
        "count": messages.len(),
        "meta": {
            "has_more_before": page.has_more_before,
            "has_more_after": page.has_more_after,
            "has_more": has_more,
            "anchor_found": page.anchor_found,
            "limit": limit,
        },
    })))
}

// ── POST /api/v1/channels/latest-messages ───────────────────────────────────

const MAX_LATEST_MESSAGE_CHANNELS: usize = 500;

#[derive(Deserialize)]
pub struct LatestMessagesRequest {
    pub channel_ids: Vec<String>,
}

/// One round trip for conversation-list previews, instead of a `limit=1` history
/// read per channel. A POST because the id list can outgrow a query string.
pub async fn latest_messages(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<LatestMessagesRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    if body.channel_ids.len() > MAX_LATEST_MESSAGE_CHANNELS {
        return Err(AppError::BadRequest(format!(
            "at most {MAX_LATEST_MESSAGE_CHANNELS} channels per request"
        )));
    }
    let user_id =
        Uuid::parse_str(&claims.sub).map_err(|_| AppError::BadRequest("bad user id".into()))?;
    let messages = messages::list_latest_messages(&state.db, user_id, &body.channel_ids).await?;
    Ok(Json(serde_json::json!({ "messages": messages })))
}

// ── POST /api/v1/channels/{channel_id}/messages/{msg_id}/cancel ─────────────

pub async fn cancel_message(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, msg_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<CancelMessageResponse>, AppError> {
    info!(
        path = "POST /api/v1/channels/:channel_id/messages/:msg_id/cancel",
        channel_id = %channel_id,
        msg_id = %msg_id,
        "handling cancel_message"
    );

    let user_id =
        crate::api::session_control::ensure_channel_member(&state, channel_id, &claims).await?;

    // 找到还在运行的占位消息，取出 bot_id + chain_id（后者用于整链取消）。
    let clicked = sqlx::query!(
        "SELECT sender_id, chain_id FROM messages
         WHERE msg_id = $1 AND channel_id = $2
           AND is_partial = TRUE AND sender_type = 'bot'",
        msg_id.to_string(),
        channel_id.to_string(),
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let bot_id = Some(clicked.sender_id.clone())
        .and_then(|raw| raw.parse::<Uuid>().ok())
        .ok_or(AppError::NotFound)?;
    let chain_id = clicked.chain_id.clone();

    // INITIATE(cancel) gate (docs/arch/ACP_EVENT_TAXONOMY.md): may this user cancel
    // the bot's running turn here? Default-allow for members; an owner can deny it
    // per role/user via the event matrix. Fail-open on a rules error.
    let role: String = sqlx::query!(
        "SELECT role FROM channel_memberships
         WHERE channel_id = $1 AND member_id = $2 AND member_type = 'user'",
        channel_id.to_string(),
        user_id.to_string(),
    )
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|r| r.role)
    .unwrap_or_else(|| "member".to_string());
    let may_cancel = crate::domain::acp_policy::allows(
        &state.db,
        &bot_id.to_string(),
        &channel_id.to_string(),
        &user_id.to_string(),
        &role,
        "session/cancel",
        crate::domain::bot_event_policy::Capability::Initiate,
    )
    .await
    .unwrap_or(true);
    if !may_cancel {
        return Err(AppError::Forbidden(
            "not authorized to cancel this bot here".into(),
        ));
    }

    // Chain-aware ⏹ (DECENTRALIZED_MESH §8): if this bot turn is part of a
    // bot@bot cascade, stop the WHOLE chain — flip the chain to `cancelled` (the
    // authoritative dispatch gate then blocks every un-launched hop) and fan the
    // existing per-msg cancel frame out to every still-in-flight bot in it.
    // Otherwise cancel just this one bot's turn (unchanged behavior).
    let (targets, reason): (Vec<(Uuid, Uuid)>, &str) = match &chain_id {
        Some(cid) => {
            let mut inflight = crate::domain::task_chains::cancel_chain(&state.db, cid, user_id)
                .await
                .unwrap_or_default();
            // A just-cancelled active chain always includes the clicked placeholder;
            // if the chain was already terminal (idempotent → empty), still cancel
            // the clicked bot so a double-click isn't a no-op.
            if inflight.is_empty() {
                inflight.push((msg_id, bot_id));
            }
            (inflight, "chain_cancelled")
        }
        None => (vec![(msg_id, bot_id)], "user_cancelled"),
    };

    let mut delivered = false;
    for (placeholder, target_bot) in &targets {
        let frame = crate::gateway::bridge_frames::cancel_frame(*placeholder, reason);
        if state.bot_locator.dispatch_task(*target_bot, frame).await {
            delivered = true;
        }
    }

    Ok(Json(CancelMessageResponse {
        msg_id: msg_id.to_string(),
        delivered,
    }))
}

/// Read the committed projection by the message ID in a v2 receipt.
pub async fn get_message(
    State(state): State<AppState>,
    Extension(claims): Extension<Claims>,
    Path((channel_id, msg_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<crate::infra::db::models::MessageDto>, AppError> {
    let account = claims
        .sub
        .parse()
        .map_err(|_| AppError::Unauthorized("invalid user_id".into()))?;
    Ok(Json(
        messages::get_message(&state.db, account, channel_id, msg_id).await?,
    ))
}
